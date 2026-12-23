#include <windows.h>
#include "WeaselServerImpl.h"
#include <WeaselPipeServer.h>
#include <WeaselMessageLoop.h>
#include <wil/resource.h>
#include <resource.h>

import std;
import weasel.log;
import weasel.text;

namespace weasel {
namespace {
struct native_context {
  std::reference_wrapper<ServerImpl> server;
  RequestHandler* handler = nullptr;
};

template <typename Function>
std::uint32_t result_word(Function&& function) {
  if constexpr (std::is_void_v<std::invoke_result_t<Function>>) {
    std::forward<Function>(function)();
    return 0;
  } else {
    return static_cast<std::uint32_t>(std::forward<Function>(function)());
  }
}

template <typename Function>
int invoke_native(void* context,
                  std::uint32_t* output,
                  Function&& function) noexcept {
  try {
    auto& native = *static_cast<native_context*>(context);
    *output =
        result_word([&] { return std::forward<Function>(function)(native); });
    return 1;
  } catch (...) {
    // Never unwind a C++ exception through Rust.
    return 0;
  }
}

// These adapters are effects selected by the Rust dispatcher, not another
// IPC command switch. The handler's native UI callbacks remain unchanged.
template <auto Method>
int session_call(void* context,
                 const weasel_native_request* request,
                 std::uint32_t* output) noexcept {
  return invoke_native(
      context, output, [&](native_context& native) -> std::uint32_t {
        if (!native.handler)
          return 0;
        return result_word(
            [&] { return (native.handler->*Method)(request->session_id); });
      });
}

template <auto Method>
int parameter_session_call(void* context,
                           const weasel_native_request* request,
                           std::uint32_t* output) noexcept {
  return invoke_native(context, output,
                       [&](native_context& native) -> std::uint32_t {
                         if (!native.handler)
                           return 0;
                         return result_word([&] {
                           return (native.handler->*Method)(
                               request->parameter, request->session_id);
                         });
                       });
}

template <auto Method>
int maintenance_call(void* context,
                     const weasel_native_request*,
                     std::uint32_t* output) noexcept {
  return invoke_native(context, output, [&](native_context& native) {
    if (native.handler)
      (native.handler->*Method)();
  });
}

RequestHandler::EatLine eat_line(PipeConnection& connection) {
  return [&connection](std::wstring& message) {
    connection << message;
    return true;
  };
}

int start_session(void* context,
                  const weasel_native_request* request,
                  std::uint32_t* output) noexcept {
  return invoke_native(
      context, output, [&](native_context& native) -> std::uint32_t {
        if (!native.handler)
          return 0;
        PipeConnection connection(request->reply,
                                  std::span{request->body, request->body_len});
        return native.handler->AddSession(connection.ReceiveBuffer(),
                                          eat_line(connection));
      });
}

int process_key(void* context,
                const weasel_native_request* request,
                std::uint32_t* output) noexcept {
  return invoke_native(context, output,
                       [&](native_context& native) -> std::uint32_t {
                         if (!native.handler)
                           return 0;
                         PipeConnection connection(request->reply, {});
                         return native.handler->ProcessKeyEvent(
                             KeyEvent(request->keycode, request->modifiers),
                             request->session_id, eat_line(connection));
                       });
}

int input_position(void* context,
                   const weasel_native_request* request,
                   std::uint32_t* output) noexcept {
  return invoke_native(context, output, [&](native_context& native) {
    if (!native.handler)
      return;
    // The wire-level geometry is already decoded; DPI conversion stays native.
    POINT lt{request->position.left, request->position.top};
    POINT rb{request->position.right, request->position.bottom};
    ::PhysicalToLogicalPointForPerMonitorDPI(nullptr, &lt);
    ::PhysicalToLogicalPointForPerMonitorDPI(nullptr, &rb);
    native.handler->UpdateInputPosition({lt.x, lt.y, rb.x, rb.y},
                                        request->session_id);
  });
}

int highlight_candidate(void* context,
                        const weasel_native_request* request,
                        std::uint32_t* output) noexcept {
  return invoke_native(
      context, output, [&](native_context& native) -> std::uint32_t {
        if (!native.handler)
          return 0;
        PipeConnection connection(request->reply, {});
        return native.handler->HighlightCandidateOnCurrentPage(
            request->parameter, request->session_id, eat_line(connection));
      });
}

int change_page(void* context,
                const weasel_native_request* request,
                std::uint32_t* output) noexcept {
  return invoke_native(
      context, output, [&](native_context& native) -> std::uint32_t {
        if (!native.handler)
          return 0;
        PipeConnection connection(request->reply, {});
        return native.handler->ChangePage(
            request->parameter != 0, request->session_id, eat_line(connection));
      });
}

int tray_command(void* context,
                 const weasel_native_request* request,
                 std::uint32_t* output) noexcept {
  return invoke_native(context, output, [&](native_context& native) {
    BOOL handled = TRUE;
    native.server.get().OnCommand(WEASEL_IPC_TRAY_COMMAND, request->parameter,
                                  request->session_id, handled);
    return handled;
  });
}

int shutdown(void* context) noexcept {
  // Only post a message. Rust already attempted the reply and released the
  // gate.
  static_cast<native_context*>(context)->server.get().Stop();
  return 1;
}

void listener_failed(void* context, std::uint32_t error) noexcept {
  try {
    weasel::log(weasel::log_level::error) << "IPC listener failed: " << error;
  } catch (...) {
  }
  static_cast<native_context*>(context)->server.get().Stop();
}

int session_effects(void* context,
                    const weasel_native_request* request,
                    std::uint32_t target,
                    std::uint32_t effects,
                    int handled) noexcept {
  try {
    auto& native = *static_cast<native_context*>(context);
    if (!native.handler)
      return 0;
    weasel::log(weasel::log_level::info)
        << "Engine IPC command: " << request->command_id
        << ", parameter = " << request->parameter
        << ", ipc_id = " << request->session_id << ", handled = " << handled;
    if (effects) {
      PipeConnection connection(request->reply, {});
      native.handler->apply_engine_effects(target, effects,
                                           eat_line(connection));
    }
    return 1;
  } catch (...) {
    return 0;
  }
}

template <auto Method>
int ui_effect(void* context) noexcept {
  std::uint32_t unused{};
  return invoke_native(context, &unused, [](native_context& native) {
    if (native.handler)
      (native.handler->*Method)();
  });
}

int move_candidates(void* context,
                    const weasel_native_request* request,
                    std::uint32_t* output) noexcept {
  return invoke_native(context, output, [&](native_context& native) {
    if (!native.handler)
      return;
    POINT lt{request->position.left, request->position.top};
    POINT rb{request->position.right, request->position.bottom};
    ::PhysicalToLogicalPointForPerMonitorDPI(nullptr, &lt);
    ::PhysicalToLogicalPointForPerMonitorDPI(nullptr, &rb);
    native.handler->move_candidates({lt.x, lt.y, rb.x, rb.y});
  });
}

int prepare_session(void* context,
                    std::uint32_t id,
                    int* inline_preedit) noexcept {
  try {
    auto& native = *static_cast<native_context*>(context);
    if (!native.handler)
      return 0;
    *inline_preedit = native.handler->prepare_session_style(id) ? 1 : 0;
    return 1;
  } catch (...) {
    return 0;
  }
}

int normalize_app(void*,
                  const wchar_t* text,
                  std::size_t length,
                  char* output,
                  std::size_t capacity,
                  std::size_t* written) noexcept {
  try {
    std::wstring name(text, length);
    // Preserve the existing Windows CRT locale-sensitive UTF-16 folding.
    to_lower(name);
    const auto utf8 = wtou8(name);
    if (utf8.size() > capacity)
      return 0;
    std::copy(utf8.begin(), utf8.end(), output);
    *written = utf8.size();
    return 1;
  } catch (...) {
    return 0;
  }
}

int finish_session(void* context, std::uint32_t id, void* reply) noexcept {
  std::uint32_t unused{};
  return invoke_native(context, &unused, [&](native_context& native) {
    if (native.handler) {
      PipeConnection connection(reply, {});
      native.handler->finish_session_style(id, eat_line(connection));
    }
  });
}

int service_environment(void* context,
                        weasel_service_environment* output) noexcept {
  try {
    auto& native = *static_cast<native_context*>(context);
    if (!native.handler)
      return 0;
    *output = native.handler->service_environment();
    return 1;
  } catch (...) {
    return 0;
  }
}

int apply_base_layer(void* context,
                     const WeaselConfig* config,
                     WeaselStyleLayer layer,
                     const char* name) noexcept {
  std::uint32_t unused{};
  return invoke_native(context, &unused, [&](native_context& native) {
    if (native.handler)
      native.handler->apply_base_layer(config, layer, name);
  });
}

constexpr weasel_server_callbacks callbacks{
    .find_session = session_call<&RequestHandler::FindSession>,
    .start_session = start_session,
    .end_session = session_call<&RequestHandler::RemoveSession>,
    .process_key = process_key,
    .focus_in = parameter_session_call<&RequestHandler::FocusIn>,
    .focus_out = parameter_session_call<&RequestHandler::FocusOut>,
    .input_position = input_position,
    .start_maintenance = maintenance_call<&RequestHandler::StartMaintenance>,
    .end_maintenance = maintenance_call<&RequestHandler::EndMaintenance>,
    .commit_composition = session_call<&RequestHandler::CommitComposition>,
    .clear_composition = session_call<&RequestHandler::ClearComposition>,
    .select_candidate =
        parameter_session_call<&RequestHandler::SelectCandidateOnCurrentPage>,
    .highlight_candidate = highlight_candidate,
    .change_page = change_page,
    .tray_command = tray_command,
    .shutdown = shutdown,
    .listener_failed = listener_failed,
    .ui =
        {
            .session_effects = session_effects,
            .hide_candidates = ui_effect<&RequestHandler::hide_candidates>,
            .move_candidates = move_candidates,
            .prepare_session = prepare_session,
            .normalize_app = normalize_app,
            .finish_session = finish_session,
            .clear_styles = ui_effect<&RequestHandler::clear_session_styles>,
            .service_environment = service_environment,
            .apply_base_layer = apply_base_layer,
            .warmup_base_style = ui_effect<&RequestHandler::warmup_base_style>,
        },
};
}  // namespace

int ServerImpl::Run() {
  native_context context{*this, m_pRequestHandler};
  auto binding = m_pRequestHandler ? m_pRequestHandler->engine_binding()
                                   : weasel_engine_binding{};
  binding.trace_requests = weasel::get_log_level() > 0 ? 1u : 0u;
  binding.ascii_enable = ID_WEASELTRAY_ENABLE_ASCII;
  binding.ascii_disable = ID_WEASELTRAY_DISABLE_ASCII;
  if (const auto error =
          weasel_server_start(runtime_.get(), pipe_name_.data(),
                              pipe_name_.size(), &callbacks, binding, &context))
    throw static_cast<DWORD>(error);
  // Native context is borrowed by Rust until the worker and every request
  // callback have joined, including on errors and session shutdown.
  auto cleanup = wil::scope_exit([this] { stop_listener(); });
  return RunMessageLoop();
}
}  // namespace weasel
