module weasel.tsf.ipc_client;

import std;
import weasel.process;

namespace weasel {
std::wstring GetPipeName() {
  std::wstring pipe_name;
  pipe_name += L"\\\\.\\pipe\\";
  pipe_name += get_username();
  pipe_name += L"\\";
  pipe_name += L"WeaselNamedPipe";
  return pipe_name;
}
}  // namespace weasel
