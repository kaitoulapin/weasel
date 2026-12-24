#include <windows.h>
#include <wil/resource.h>
#include <gtest/gtest.h>
#include <WeaselIPC.h>
#include <thread>
#include <cstdlib>
#include <type_traits>

#include "../test_common/ipc/mock_server.h"

static_assert(!std::is_copy_constructible_v<weasel::Server>);
static_assert(!std::is_move_constructible_v<weasel::server_impl>);

TEST(NativeMessageLoop, CommandsAndTrayRefresh) {
  auto com = wil::CoInitializeEx(COINIT_APARTMENTTHREADED);
  weasel::server_impl server;
  // Exercise the actual production WndProc without the live IME's mutex or
  // pipe.
  const HWND hwnd =
      server.create_message_window(L"WeaselNativeMessageLoopTest");
  ASSERT_NE(hwnd, nullptr);
  EXPECT_EQ(server.window(), hwnd);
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
  server.add_menu_handler(1234, command);
  server.set_tray_refresh_callback([&] {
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
  EXPECT_EQ(0, weasel_test_run_message_loop());
  EXPECT_TRUE(dispatched);
  EXPECT_EQ(refreshed, 2);
  EXPECT_TRUE(::DestroyWindow(hwnd));
  EXPECT_TRUE(server.window() == nullptr);
}
