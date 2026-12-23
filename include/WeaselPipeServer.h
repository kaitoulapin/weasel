#pragma once
#include <functional>
#include <stop_token>
#include <PipeChannel.h>
#include <WeaselIPC.h>

namespace weasel {

using PipeConnection = PipeChannel<DWORD, PipeMessage>;

class PipeServer {
 public:
  using ServerHandler = std::function<void(PipeMessage, PipeConnection&)>;

  PipeServer(std::wstring name, SECURITY_ATTRIBUTES* security);
  void Listen(std::stop_token stop, const ServerHandler& handler);

 private:
  std::wstring name_;
  SECURITY_ATTRIBUTES* security_;
};

}  // namespace weasel
