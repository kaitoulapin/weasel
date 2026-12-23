#include <windows.h>
#include <wil/resource.h>
#include <gtest/gtest.h>
#include <WeaselMessageLoop.h>
#include "../../WeaselIPCServer/WeaselServerImpl.h"
#include <thread>
#include <cstdlib>

TEST(NativeMessageLoop, CommandsAndTrayRefresh) {
  auto com = wil::CoInitializeEx(COINIT_APARTMENTTHREADED);
  weasel::ServerImpl server;
  // Exercise the actual production WndProc without the live IME's mutex or
  // pipe.
  const HWND hwnd = server.CreateMessageWindow(L"WeaselNativeMessageLoopTest");
  ASSERT_NE(hwnd, nullptr);
  EXPECT_EQ(server.GetHWnd(), hwnd);
  EXPECT_TRUE((::GetWindowLongPtrW(hwnd, GWL_STYLE) & WS_DISABLED) != 0);
  EXPECT_TRUE((::GetWindowLongPtrW(hwnd, GWL_EXSTYLE) & WS_EX_TRANSPARENT) !=
              0);
  EXPECT_EQ(::SendMessageW(hwnd, WM_QUERYENDSESSION, 0, 0), TRUE);
  bool dispatched = false;
  int refreshed = 0;
  weasel::CommandHandler command = [&] {
    dispatched = true;
    return true;
  };
  server.AddMenuHandler(1234, command);
  server.SetTrayRefreshCallback([&] {
    if (++refreshed == 2)
      ::PostMessageW(hwnd, WM_CLOSE, 0, 0);
  });
  wil::unique_handle done(::CreateEventW(nullptr, TRUE, FALSE, nullptr));
  ASSERT_TRUE(done);
  std::jthread notifier([hwnd, event = done.get()] {
    if (!::PostMessageW(hwnd, WM_COMMAND, 1234, 0) ||
        !::PostMessageW(hwnd, WM_WEASEL_SERVICE_NOTIFY, 0, 0) ||
        !::PostMessageW(hwnd, WM_WEASEL_SERVICE_NOTIFY, 1, 0) ||
        ::WaitForSingleObject(event, 5000) != WAIT_OBJECT_0)
      std::abort();
  });
  auto signal = wil::scope_exit([&] { ::SetEvent(done.get()); });
  EXPECT_EQ(0, weasel::RunMessageLoop());
  EXPECT_TRUE(dispatched);
  EXPECT_EQ(refreshed, 2);
  EXPECT_TRUE(::DestroyWindow(hwnd));
  EXPECT_TRUE(server.GetHWnd() == nullptr);
}
