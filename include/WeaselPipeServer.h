#pragma once

#include <WeaselIPC.h>
#include <cstdint>
#include <functional>
#include <span>
#include <stop_token>
#include <string>
#include <string_view>
#include <vector>

namespace weasel {

enum class pipe_security { system_default, weasel };

// Non-owning facade for the existing request handler. The Rust worker owns
// the actual endpoint, cancellation event and reusable response buffer.
class PipeConnection {
 public:
  PipeConnection(void* reply, std::span<const std::uint8_t> body);
  PipeConnection(const PipeConnection&) = delete;
  PipeConnection& operator=(const PipeConnection&) = delete;
  PipeConnection(PipeConnection&&) = delete;
  PipeConnection& operator=(PipeConnection&&) = delete;
  ~PipeConnection() = default;

  PipeConnection& operator<<(std::wstring_view value);
  wchar_t* ReceiveBuffer();
  void Send(DWORD result);

 private:
  void* reply_;
  std::span<const std::uint8_t> body_;
  // The legacy client metadata parser expects a zero-padded writable buffer.
  // Allocate it only when asked for incoming text (not on ordinary key events).
  std::vector<wchar_t> input_;
};

class PipeServer {
 public:
  using ServerHandler = std::function<void(PipeMessage, PipeConnection&)>;

  PipeServer(std::wstring name, pipe_security security);
  void Listen(std::stop_token stop, const ServerHandler& handler);

 private:
  std::wstring name_;
  pipe_security security_;
};

}  // namespace weasel
