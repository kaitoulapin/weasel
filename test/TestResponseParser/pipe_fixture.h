#pragma once

#include <ipc/client.h>
#include "../test-common/ipc/legacy_protocol.h"
#include <cstdint>
#include <functional>
#include <span>
#include <stop_token>
#include <string>
#include <string_view>
#include <vector>

namespace weasel::test {

enum class pipe_security { system_default, weasel };

// Non-owning facade for the existing request handler. The Rust worker owns
// the actual endpoint, cancellation event and reusable response buffer.
class pipe_test_connection {
 public:
  pipe_test_connection(void* reply, std::span<const std::uint8_t> body);
  pipe_test_connection(const pipe_test_connection&) = delete;
  pipe_test_connection& operator=(const pipe_test_connection&) = delete;
  pipe_test_connection(pipe_test_connection&&) = delete;
  pipe_test_connection& operator=(pipe_test_connection&&) = delete;
  ~pipe_test_connection() = default;

  pipe_test_connection& operator<<(std::wstring_view value);
  wchar_t* receive_buffer();
  void send(DWORD result);

 private:
  void* reply_;
  std::span<const std::uint8_t> body_;
  // The legacy client metadata parser expects a zero-padded writable buffer.
  // Allocate it only when asked for incoming text (not on ordinary key events).
  std::vector<wchar_t> input_;
};

class pipe_test_server {
 public:
  using server_handler =
      std::function<void(PipeMessage, pipe_test_connection&)>;

  pipe_test_server(std::wstring name, pipe_security security);
  void listen(std::stop_token stop, const server_handler& handler);

 private:
  std::wstring name_;
  pipe_security security_;
};

}  // namespace weasel::test
