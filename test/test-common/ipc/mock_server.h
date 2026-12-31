#pragma once
#include "legacy-server/server.h"
#include <weasel_server_runtime.h>
#include <string_view>

import weasel.ipc.server;

extern "C" int weasel_test_run_message_loop();

namespace weasel {
namespace test {
// Mock only the current native request boundary; no legacy engine API.
struct mock_handler : RequestHandler {
  virtual std::uint32_t handle(const weasel_native_request&) { return 0; }
};
bool append_reply(const weasel_native_request&, std::wstring_view);
int run_mock_server(server_impl&, mock_handler&);
}  // namespace test
}  // namespace weasel
