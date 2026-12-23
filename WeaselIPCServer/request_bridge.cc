#include <windows.h>
#include "WeaselServerImpl.h"
#include <WeaselPipeServer.h>

import std;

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
};
}  // namespace

void ServerImpl::listen_requests(std::stop_token stop) {
  native_context context{*this, m_pRequestHandler};
  WeaselPipeStop* raw_stop = nullptr;
  if (const auto error = weasel_pipe_stop_create(&raw_stop))
    throw static_cast<DWORD>(error);
  const std::unique_ptr<WeaselPipeStop, decltype(&weasel_pipe_stop_free)>
      cancellation(raw_stop, weasel_pipe_stop_free);
  const std::stop_callback wake(
      stop, [&] { weasel_pipe_stop_request(cancellation.get()); });
  // The native context and cancellation remain alive until every Rust
  // worker has joined. ServerImpl still pumps sent messages during stop.
  if (const auto error = weasel_server_listen(
          dispatcher_.get(), pipe_name_.data(), pipe_name_.size(),
          cancellation.get(), &callbacks, &context))
    throw static_cast<DWORD>(error);
}
}  // namespace weasel
