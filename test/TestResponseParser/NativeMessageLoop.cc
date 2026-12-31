#include <windows.h>
#include <wil/resource.h>
#include <gtest/gtest.h>
#include <ipc/client.h>
#include <thread>
#include <cstdlib>
#include <type_traits>

#include "../test-common/ipc/mock_server.h"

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

TEST(NativeMessageLoop, ClassIdentityAndOwnerLifetime) {
  auto com = wil::CoInitializeEx(COINIT_APARTMENTTHREADED);
  constexpr auto class_name = L"WeaselNativeWindowIdentityTest";
  HWND hwnd = nullptr;
  {
    weasel::server_impl server;
    hwnd = server.create_message_window(class_name);
    ASSERT_NE(hwnd, nullptr);
    EXPECT_EQ(::FindWindowW(class_name, class_name), hwnd);
    EXPECT_EQ(::GetAncestor(hwnd, GA_ROOT), hwnd);
    EXPECT_EQ(::GetClassLongPtrW(hwnd, GCL_STYLE),
              static_cast<ULONG_PTR>(CS_HREDRAW | CS_VREDRAW | CS_DBLCLKS));
    EXPECT_EQ(server.create_message_window(class_name), hwnd);
    EXPECT_EQ(::GetWindowLongPtrW(hwnd, GWLP_USERDATA), 0);
    // A second owner of the same registered class must have its own handler.
    weasel::server_impl second;
    const HWND other = second.create_message_window(class_name);
    ASSERT_NE(other, nullptr);
    EXPECT_NE(other, hwnd);
    int first_calls = 0;
    int second_calls = 0;
    server.set_tray_refresh_callback([&] { ++first_calls; });
    second.set_tray_refresh_callback([&] { ++second_calls; });
    ::SendMessageW(hwnd, WM_WEASEL_SERVICE_NOTIFY, 0, 0);
    ::SendMessageW(other, WM_WEASEL_SERVICE_NOTIFY, 0, 0);
    EXPECT_EQ(first_calls, 1);
    EXPECT_EQ(second_calls, 1);
    EXPECT_TRUE(::DestroyWindow(other));
    EXPECT_EQ(second.window(), nullptr);
    EXPECT_EQ(server.window(), hwnd);
    ASSERT_NE(second.create_message_window(class_name), nullptr);
  }
  EXPECT_FALSE(::IsWindow(hwnd));
}

TEST(NativeMessageLoop, SessionShutdownAndRecreation) {
  struct handler : weasel::RequestHandler {
    int finalized = 0;
    void Finalize() override { ++finalized; }
  } request;
  auto com = wil::CoInitializeEx(COINIT_APARTMENTTHREADED);
  weasel::server_impl server;
  server.set_request_handler(&request);
  const HWND hwnd =
      server.create_message_window(L"WeaselNativeSessionShutdownTest");
  ASSERT_NE(hwnd, nullptr);
  EXPECT_EQ(::SendMessageW(hwnd, WM_QUERYENDSESSION, 0, 0), TRUE);
  ::SendMessageW(hwnd, WM_ENDSESSION, FALSE, 0);
  EXPECT_EQ(request.finalized, 0);
  ::SendMessageW(hwnd, WM_ENDSESSION, TRUE, 0);
  ::SendMessageW(hwnd, WM_ENDSESSION, TRUE, 0);
  EXPECT_EQ(request.finalized, 1);
  EXPECT_TRUE(::DestroyWindow(hwnd));
  EXPECT_EQ(server.window(), nullptr);
  ASSERT_NE(server.create_message_window(L"WeaselNativeSessionShutdownTest"),
            nullptr);
}

TEST(NativeMessageLoop, ForeignClassRegistrationIsNotReused) {
  constexpr auto class_name = L"WeaselNativeForeignClassTest";
  WNDCLASSW existing{};
  existing.hInstance = ::GetModuleHandleW(nullptr);
  existing.lpfnWndProc = ::DefWindowProcW;
  existing.lpszClassName = class_name;
  ASSERT_NE(::RegisterClassW(&existing), 0);
  auto unregister = wil::scope_exit(
      [&] { ::UnregisterClassW(class_name, existing.hInstance); });
  weasel::server_impl server;
  EXPECT_EQ(server.create_message_window(class_name), nullptr);
  EXPECT_EQ(::GetLastError(), ERROR_CLASS_ALREADY_EXISTS);
  EXPECT_EQ(server.window(), nullptr);
}
