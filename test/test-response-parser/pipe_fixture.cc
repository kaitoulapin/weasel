#include <windows.h>
#include "../test-common/ipc/legacy_protocol.h"
#include "pipe_fixture.h"
#include <weasel_ipc_server.h>

import std;

extern "C" {
struct WeaselPipeStop;
std::uint32_t weasel_pipe_stop_create(WeaselPipeStop** output);
void weasel_pipe_stop_request(const WeaselPipeStop* stop);
void weasel_pipe_stop_free(WeaselPipeStop* stop);

// The callback owns neither the incoming bytes nor the reply writer.
// Both stay valid only during this synchronous invocation.
using WeaselPipeHandler = int (*)(const void* context,
                                  std::uint32_t command,
                                  std::uint32_t parameter,
                                  std::uint32_t session_id,
                                  const std::uint8_t* body,
                                  std::size_t body_len,
                                  void* reply);

std::uint32_t weasel_pipe_listen(const wchar_t* name,
                                 std::size_t name_len,
                                 int weasel_security,
                                 const WeaselPipeStop* stop,
                                 WeaselPipeHandler handler,
                                 const void* context);
std::uint32_t weasel_pipe_send_reply(void* reply, std::uint32_t result);
}

namespace weasel::test {
namespace {
constexpr std::size_t legacy_body_bytes = 64 * 1024;

void throw_on_error(std::uint32_t error) {
  if (error)
    throw static_cast<DWORD>(error);
}

int dispatch_request(const void* context,
                     std::uint32_t command,
                     std::uint32_t parameter,
                     std::uint32_t session_id,
                     const std::uint8_t* body,
                     std::size_t body_len,
                     void* reply) noexcept {
  try {
    const auto& handler =
        *static_cast<const pipe_test_server::server_handler*>(context);
    pipe_test_connection connection(reply, std::span{body, body_len});
    handler(PipeMessage{static_cast<WEASEL_IPC_COMMAND>(command), parameter,
                        session_id},
            connection);
    return 1;
  } catch (...) {
    // Native exceptions must not cross a Rust/C ABI callback boundary.
    return 0;
  }
}
}  // namespace

pipe_test_connection::pipe_test_connection(void* reply,
                                           std::span<const std::uint8_t> body)
    : reply_(reply), body_(body) {}

pipe_test_connection& pipe_test_connection::operator<<(
    std::wstring_view value) {
  static_assert(sizeof(wchar_t) == sizeof(std::uint16_t));
  throw_on_error(weasel_pipe_append_reply(reply_, value.data(), value.size()));
  return *this;
}

wchar_t* pipe_test_connection::receive_buffer() {
  if (input_.empty()) {
    if (body_.size() > legacy_body_bytes)
      throw static_cast<DWORD>(ERROR_INVALID_DATA);
    input_.resize(legacy_body_bytes / sizeof(wchar_t) + 1);
    if (!body_.empty())
      std::memcpy(input_.data(), body_.data(), body_.size());
  }
  return input_.data();
}

void pipe_test_connection::send(DWORD result) {
  throw_on_error(weasel_pipe_send_reply(reply_, result));
}

pipe_test_server::pipe_test_server(std::wstring name, pipe_security security)
    : name_(std::move(name)), security_(security) {}

void pipe_test_server::listen(std::stop_token stop,
                              const server_handler& handler) {
  WeaselPipeStop* raw_stop = nullptr;
  throw_on_error(weasel_pipe_stop_create(&raw_stop));
  const std::unique_ptr<WeaselPipeStop, decltype(&weasel_pipe_stop_free)>
      stopped(raw_stop, weasel_pipe_stop_free);
  const std::stop_callback wake(
      stop, [&] { weasel_pipe_stop_request(stopped.get()); });
  // Blocking call: Rust joins all workers before these borrowed objects
  // go out of scope. The host's sent-message pumping join remains unchanged.
  throw_on_error(weasel_pipe_listen(
      name_.data(), name_.size(), security_ == pipe_security::weasel,
      stopped.get(), dispatch_request, std::addressof(handler)));
}

}  // namespace weasel::test
