#include <windows.h>
#include <WeaselMessageLoop.h>

namespace weasel {

int RunMessageLoop() {
  MSG msg{};
  for (;;) {
    const BOOL result = ::GetMessageW(&msg, nullptr, 0, 0);
    if (result == -1)
      return -1;
    if (result == 0)
      return static_cast<int>(msg.wParam);
    ::TranslateMessage(&msg);
    ::DispatchMessageW(&msg);
  }
}

}  // namespace weasel
