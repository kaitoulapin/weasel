#include "legacy_request_handler.h"
#include "../../../WeaselIPCServer/WeaselServerImpl.h"
#include <WeaselPipeServer.h>

import std;
import weasel.log;

namespace weasel::test {
namespace {
struct native_context {
  ServerImpl& server;
  legacy_request_handler& handler;
};

RequestHandler::EatLine eat_line(PipeConnection& connection) {
  return [&connection](std::wstring& message) {
    connection << message;
    return true;
  };
}

// This adapter is linked only into the independent native test programs.
// Rust still controls decoding, serialization, acknowledgement and shutdown.
int test_request(void* context,
                 const weasel_native_request* request,
                 std::uint32_t* output) noexcept {
  try {
    auto& native = *static_cast<native_context*>(context);
    auto& handler = native.handler;
    const auto id = request->session_id;
    const auto parameter = request->parameter;
    *output = 0;
    switch (request->command_id) {
      case WEASEL_IPC_ECHO:
        *output = handler.FindSession(id);
        break;
      case WEASEL_IPC_START_SESSION: {
        PipeConnection connection(request->reply,
                                  std::span{request->body, request->body_len});
        *output = handler.AddSession(connection.ReceiveBuffer(),
                                     eat_line(connection));
        break;
      }
      case WEASEL_IPC_END_SESSION:
        *output = handler.RemoveSession(id);
        break;
      case WEASEL_IPC_PROCESS_KEY_EVENT: {
        PipeConnection connection(request->reply, {});
        *output = handler.ProcessKeyEvent(
            KeyEvent(request->keycode, request->modifiers), id,
            eat_line(connection));
        break;
      }
      case WEASEL_IPC_FOCUS_IN:
        handler.FocusIn(parameter, id);
        break;
      case WEASEL_IPC_FOCUS_OUT:
        handler.FocusOut(parameter, id);
        break;
      case WEASEL_IPC_UPDATE_INPUT_POS: {
        POINT lt{request->position.left, request->position.top};
        POINT rb{request->position.right, request->position.bottom};
        ::PhysicalToLogicalPointForPerMonitorDPI(nullptr, &lt);
        ::PhysicalToLogicalPointForPerMonitorDPI(nullptr, &rb);
        handler.UpdateInputPosition({lt.x, lt.y, rb.x, rb.y}, id);
        break;
      }
      case WEASEL_IPC_START_MAINTENANCE:
        handler.StartMaintenance();
        break;
      case WEASEL_IPC_END_MAINTENANCE:
        handler.EndMaintenance();
        break;
      case WEASEL_IPC_COMMIT_COMPOSITION:
        handler.CommitComposition(id);
        break;
      case WEASEL_IPC_CLEAR_COMPOSITION:
        handler.ClearComposition(id);
        break;
      case WEASEL_IPC_SELECT_CANDIDATE_ON_CURRENT_PAGE:
        handler.SelectCandidateOnCurrentPage(parameter, id);
        break;
      case WEASEL_IPC_HIGHLIGHT_CANDIDATE_ON_CURRENT_PAGE: {
        PipeConnection connection(request->reply, {});
        *output = handler.HighlightCandidateOnCurrentPage(parameter, id,
                                                          eat_line(connection));
        break;
      }
      case WEASEL_IPC_CHANGE_PAGE: {
        PipeConnection connection(request->reply, {});
        *output = handler.ChangePage(parameter != 0, id, eat_line(connection));
        break;
      }
      case WEASEL_IPC_TRAY_COMMAND: {
        BOOL handled = TRUE;
        native.server.OnCommand(WEASEL_IPC_TRAY_COMMAND, parameter, id,
                                handled);
        *output = handled;
        break;
      }
      default:
        return 0;
    }
    return 1;
  } catch (...) {
    return 0;
  }
}

int shutdown(void* context) noexcept {
  static_cast<native_context*>(context)->server.Stop();
  return 1;
}

void listener_failed(void* context, std::uint32_t error) noexcept {
  try {
    weasel::log(weasel::log_level::error)
        << "IPC test listener failed: " << error;
  } catch (...) {
  }
  static_cast<native_context*>(context)->server.Stop();
}

constexpr weasel_server_callbacks callbacks{
    .request = test_request,
    .shutdown = shutdown,
    .listener_failed = listener_failed,
};
}  // namespace

int run_mock_server(ServerImpl& server, legacy_request_handler& handler) {
  native_context context{server, handler};
  server.SetRequestHandler(&handler);
  return server.run_with_callbacks(callbacks, &context);
}
}  // namespace weasel::test
