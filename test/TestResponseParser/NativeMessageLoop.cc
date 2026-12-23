#include <windows.h>
#include <wil/resource.h>
#include <boost/detail/lightweight_test.hpp>
#include <WeaselMessageLoop.h>
#include "../../WeaselIPCServer/WeaselServerImpl.h"
#include <thread>
#include <cstdlib>

void test_native_message_loop() {
  auto com = wil::CoInitializeEx(COINIT_APARTMENTTHREADED);
  weasel::ServerImpl server;
  // Exercise the actual production WndProc without the live IME's mutex or
  // pipe.
  const HWND hwnd = server.CreateMessageWindow(L"WeaselNativeMessageLoopTest");
  BOOST_TEST(hwnd != nullptr);
  if (!hwnd)
    return;
  BOOST_TEST_EQ(server.GetHWnd(), hwnd);
  BOOST_TEST((::GetWindowLongPtrW(hwnd, GWL_STYLE) & WS_DISABLED) != 0);
  BOOST_TEST((::GetWindowLongPtrW(hwnd, GWL_EXSTYLE) & WS_EX_TRANSPARENT) != 0);
  BOOST_TEST_EQ(::SendMessageW(hwnd, WM_QUERYENDSESSION, 0, 0), TRUE);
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
  BOOST_TEST(static_cast<bool>(done));
  if (!done)
    return;
  std::jthread notifier([hwnd, event = done.get()] {
    if (!::PostMessageW(hwnd, WM_COMMAND, 1234, 0) ||
        !::PostMessageW(hwnd, WM_WEASEL_SERVICE_NOTIFY, 0, 0) ||
        !::PostMessageW(hwnd, WM_WEASEL_SERVICE_NOTIFY, 1, 0) ||
        ::WaitForSingleObject(event, 5000) != WAIT_OBJECT_0)
      std::abort();
  });
  auto signal = wil::scope_exit([&] { ::SetEvent(done.get()); });
  BOOST_TEST_EQ(0, weasel::RunMessageLoop());
  BOOST_TEST(dispatched);
  BOOST_TEST_EQ(refreshed, 2);
  BOOST_TEST(::DestroyWindow(hwnd));
  BOOST_TEST(server.GetHWnd() == nullptr);
}
