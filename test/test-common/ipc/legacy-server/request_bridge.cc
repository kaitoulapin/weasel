module;
#include <windows.h>
#include "../legacy_protocol.h"
#include "server.h"
#include <weasel_server_runtime.h>
#include <weasel_ipc_server.h>
#include <wil/resource.h>
#include <resource.h>

module weasel.ipc.server;
import std;
import weasel.log;
import weasel.text;

namespace weasel {
namespace {
struct native_context {
  std::reference_wrapper<server_impl> server;
  RequestHandler* handler = nullptr;
};

template <typename Function>
  requires std::invocable<const Function&>
std::uint32_t result_word(const Function& function) {
  if constexpr (std::is_void_v<std::invoke_result_t<const Function&>>) {
    std::invoke(function);
    return 0;
  } else {
    return static_cast<std::uint32_t>(std::invoke(function));
  }
}

template <typename Function>
  requires std::invocable<const Function&, native_context&>
int invoke_native(void* context,
                  std::uint32_t* output,
                  const Function& function) noexcept {
  try {
    auto& native = *static_cast<native_context*>(context);
    *output = result_word([&] { return std::invoke(function, native); });
    return 1;
  } catch (...) {
    // Never unwind a C++ exception through Rust.
    return 0;
  }
}

// The Rust reply writer remains borrowed for this synchronous native callback.
RequestHandler::EatLine eat_line(void* reply) {
  return [reply](std::wstring& message) {
    if (const auto error =
            weasel_pipe_append_reply(reply, message.data(), message.size()))
      throw static_cast<DWORD>(error);
    return true;
  };
}

int tray_command(void* context,
                 const weasel_native_request* request,
                 std::uint32_t* output) noexcept {
  return invoke_native(context, output, [&](native_context& native) {
    if (request->command_id == WEASEL_IPC_RELOAD_RENDER_PREFERENCES)
      return native.handler && native.handler->reload_render_preferences(
                                   request->parameter)
                 ? TRUE
                 : FALSE;
    BOOL handled = TRUE;
    native.server.get().on_command(WEASEL_IPC_TRAY_COMMAND, request->parameter,
                                   request->session_id, handled);
    return handled;
  });
}

int shutdown(void* context) noexcept {
  // Only post a message. Rust already attempted the reply and released the
  // gate.
  static_cast<native_context*>(context)->server.get().stop();
  return 1;
}

void listener_failed(void* context, std::uint32_t error) noexcept {
  try {
    weasel::log(weasel::log_level::error) << "IPC listener failed: " << error;
  } catch (...) {
  }
  static_cast<native_context*>(context)->server.get().stop();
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
      native.handler->apply_engine_effects(target, effects,
                                           eat_line(request->reply));
    }
    return 1;
  } catch (...) {
    return 0;
  }
}

template <auto Method>
  requires std::invocable<decltype(Method), RequestHandler&>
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
      native.handler->finish_session_style(id, eat_line(reply));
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
    .request = tray_command,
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

int server_impl::run(const std::function<int()>& message_loop) {
  native_context context{*this, request_handler_};
  return run_with_callbacks(callbacks, &context, message_loop);
}

int server_impl::run_with_callbacks(const weasel_server_callbacks& callbacks,
                                    void* context,
                                    const std::function<int()>& message_loop) {
  const weasel_server_options options{weasel::get_log_level() > 0 ? 1u : 0u,
                                      ID_WEASELTRAY_ENABLE_ASCII,
                                      ID_WEASELTRAY_DISABLE_ASCII};
  if (const auto error =
          weasel_server_start(&*runtime_, pipe_name_.data(), pipe_name_.size(),
                              &callbacks, options, context))
    throw static_cast<DWORD>(error);
  // Native context is borrowed by Rust until the worker and every request
  // callback have joined, including on errors and session shutdown.
  auto cleanup = wil::scope_exit([this] { stop_listener(); });
  return message_loop();
}
}  // namespace weasel
