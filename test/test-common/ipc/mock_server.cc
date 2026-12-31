#include <weasel_ipc_server.h>
#include "legacy_protocol.h"
#include "mock_server.h"

import weasel.log;

namespace weasel::test {
bool append_reply(const weasel_native_request& request,
                  std::wstring_view text) {
  return weasel_pipe_append_reply(request.reply, text.data(), text.size()) == 0;
}

namespace {
struct native_context {
  server_impl& server;
  mock_handler& handler;
};

int request(void* context,
            const weasel_native_request* input,
            std::uint32_t* output) noexcept {
  try {
    auto& native = *static_cast<native_context*>(context);
    if (input->command_id == WEASEL_IPC_TRAY_COMMAND) {
      BOOL handled = TRUE;
      native.server.on_command(WEASEL_IPC_TRAY_COMMAND, input->parameter,
                               input->session_id, handled);
      *output = static_cast<std::uint32_t>(handled);
    } else {
      *output = native.handler.handle(*input);
    }
    return 1;
  } catch (...) {
    return 0;
  }
}

int shutdown(void* context) noexcept {
  static_cast<native_context*>(context)->server.stop();
  return 1;
}

void listener_failed(void* context, std::uint32_t error) noexcept {
  try {
    weasel::log(weasel::log_level::error)
        << "IPC test listener failed: " << error;
  } catch (...) {
  }
  static_cast<native_context*>(context)->server.stop();
}

constexpr weasel_server_callbacks callbacks{
    .request = request,
    .shutdown = shutdown,
    .listener_failed = listener_failed,
};
}  // namespace

int run_mock_server(server_impl& server, mock_handler& handler) {
  native_context context{server, handler};
  server.set_request_handler(&handler);
  return server.run_with_callbacks(callbacks, &context,
                                   weasel_test_run_message_loop);
}
}  // namespace weasel::test
