#include <windows.h>
#include "../test-common/ipc/legacy_protocol.h"
#include <wil/resource.h>
#include <gtest/gtest.h>
#include <pipe_channel.h>
#include <weasel_server_startup.h>
#include <atomic>
#include <chrono>
#include <cstdlib>
#include <cstring>
#include <functional>
#include <string>
#include <thread>
#include <vector>
#include "../test-common/ipc/mock_server.h"

namespace {
class RecordingHandler final : public weasel::test::mock_handler {
 public:
  std::uint32_t handle(const weasel_native_request& request) override {
    const auto id = request.session_id;
    const auto param = request.parameter;
    using weasel::test::append_reply;
    switch (request.command_id) {
      case WEASEL_IPC_ECHO:
        calls.push_back("echo");
        EXPECT_EQ(id, 17u);
        return id;
      case WEASEL_IPC_START_SESSION: {
        calls.push_back("start");
        std::wstring body(request.body_len / sizeof(wchar_t), L'\0');
        std::memcpy(body.data(), request.body, body.size() * sizeof(wchar_t));
        EXPECT_EQ(body, L"session.client_app=test.exe\n.\n");
        EXPECT_TRUE(append_reply(request, L"started"));
        return 17;
      }
      case WEASEL_IPC_END_SESSION:
        calls.push_back("end");
        EXPECT_EQ(id, 17u);
        return 71;
      case WEASEL_IPC_PROCESS_KEY_EVENT:
        calls.push_back("key");
        EXPECT_EQ(id, 17u);
        EXPECT_EQ(request.keycode, 0x1234u);
        EXPECT_EQ(request.modifiers, 0xabcdu);
        EXPECT_TRUE(append_reply(request, L"候選😀"));
        return 1;
      case WEASEL_IPC_FOCUS_IN:
        calls.push_back("focus_in");
        EXPECT_EQ(param, 9u);
        EXPECT_EQ(id, 17u);
        break;
      case WEASEL_IPC_FOCUS_OUT:
        calls.push_back("focus_out");
        EXPECT_EQ(param, 10u);
        EXPECT_EQ(id, 17u);
        break;
      case WEASEL_IPC_UPDATE_INPUT_POS:
        calls.push_back("position");
        EXPECT_EQ(id, 17u);
        EXPECT_GE(request.position.right, request.position.left);
        EXPECT_GE(request.position.bottom, request.position.top);
        break;
      case WEASEL_IPC_START_MAINTENANCE:
        calls.push_back("maintenance_start");
        break;
      case WEASEL_IPC_END_MAINTENANCE:
        calls.push_back("maintenance_end");
        break;
      case WEASEL_IPC_COMMIT_COMPOSITION:
        calls.push_back("commit");
        EXPECT_EQ(id, 17u);
        break;
      case WEASEL_IPC_CLEAR_COMPOSITION:
        calls.push_back("clear");
        EXPECT_EQ(id, 17u);
        break;
      case WEASEL_IPC_SELECT_CANDIDATE_ON_CURRENT_PAGE:
        calls.push_back("select");
        EXPECT_EQ(param, 2u);
        EXPECT_EQ(id, 17u);
        break;
      case WEASEL_IPC_HIGHLIGHT_CANDIDATE_ON_CURRENT_PAGE:
        calls.push_back("highlight");
        EXPECT_EQ(param, 1u);
        EXPECT_EQ(id, 17u);
        EXPECT_TRUE(append_reply(request, L"highlight"));
        return 1;
      case WEASEL_IPC_CHANGE_PAGE:
        calls.push_back("page");
        EXPECT_NE(param, 0u);
        EXPECT_EQ(id, 17u);
        EXPECT_TRUE(append_reply(request, L"page"));
        return 1;
      default:
        ADD_FAILURE() << "Unexpected command " << request.command_id;
        break;
    }
    return 0;
  }

  std::vector<std::string> calls;
};
}  // namespace

TEST(ServerDispatch, NativeClientAllCommandsAndShutdown) {
  auto com = wil::CoInitializeEx(COINIT_APARTMENTTHREADED);
  const auto pipe = L"\\\\.\\pipe\\WeaselServerDispatchTest-" +
                    std::to_wstring(::GetCurrentProcessId());
  RecordingHandler handler;
  weasel::server_impl server(pipe);
  server.set_request_handler(&handler);
  const HWND hwnd =
      server.create_message_window(L"WeaselServerDispatchTestWindow");
  ASSERT_NE(hwnd, nullptr);

  weasel::CommandHandler tray = [&] {
    handler.calls.push_back("tray");
    return true;
  };
  server.add_menu_handler(4242, tray);

  wil::unique_handle finished(::CreateEventW(nullptr, TRUE, FALSE, nullptr));
  ASSERT_TRUE(finished);
  std::jthread watchdog([&] {
    if (::WaitForSingleObject(finished.get(), 10000) != WAIT_OBJECT_0)
      std::abort();
  });
  auto signal = wil::scope_exit([&] { ::SetEvent(finished.get()); });

  std::jthread client([&] {
    bool completed = false;
    auto ensure_stop = wil::scope_exit([&] {
      if (!completed)
        ::PostMessageW(hwnd, WM_CLOSE, 0, 0);
    });
    bool ready = false;
    for (int attempt = 0; attempt < 100; ++attempt) {
      if (::WaitNamedPipeW(pipe.c_str(), 30)) {
        ready = true;
        break;
      }
      std::this_thread::sleep_for(std::chrono::milliseconds(10));
    }
    ASSERT_TRUE(ready);
    weasel::PipeChannel<weasel::PipeMessage> channel(pipe);
    ASSERT_TRUE(channel.Connect());

    auto send = [&](WEASEL_IPC_COMMAND command, DWORD parameter,
                    DWORD id = 17) {
      weasel::PipeMessage message{command, parameter, id};
      return channel.Transact(message);
    };
    auto body_is = [&](std::wstring_view expected) {
      const std::function<bool(LPWSTR, DWORD)> read = [&](LPWSTR text, DWORD) {
        return std::wstring_view(text) == expected;
      };
      return channel.HandleResponseData(read);
    };

    channel << L"session.client_app=test.exe\n.\n";
    EXPECT_EQ(send(WEASEL_IPC_START_SESSION, 0, 0), 17u);
    EXPECT_TRUE(body_is(L"started"));
    EXPECT_EQ(send(WEASEL_IPC_ECHO, 0), 17u);
    EXPECT_EQ(send(WEASEL_IPC_PROCESS_KEY_EVENT, 0xabcd1234), 1u);
    EXPECT_TRUE(body_is(L"候選😀"));
    EXPECT_EQ(send(WEASEL_IPC_FOCUS_IN, 9), 0u);
    EXPECT_EQ(send(WEASEL_IPC_UPDATE_INPUT_POS, 0x81fff800), 0u);
    EXPECT_EQ(send(WEASEL_IPC_FOCUS_OUT, 10), 0u);
    EXPECT_EQ(send(WEASEL_IPC_START_MAINTENANCE, 0, 0), 0u);
    EXPECT_EQ(send(WEASEL_IPC_END_MAINTENANCE, 0, 0), 0u);
    EXPECT_EQ(send(WEASEL_IPC_COMMIT_COMPOSITION, 0), 0u);
    EXPECT_EQ(send(WEASEL_IPC_CLEAR_COMPOSITION, 0), 0u);
    EXPECT_EQ(send(WEASEL_IPC_SELECT_CANDIDATE_ON_CURRENT_PAGE, 2), 0u);
    EXPECT_EQ(send(WEASEL_IPC_HIGHLIGHT_CANDIDATE_ON_CURRENT_PAGE, 1), 0u);
    EXPECT_TRUE(body_is(L"highlight"));
    EXPECT_EQ(send(WEASEL_IPC_CHANGE_PAGE, 7), 0u);
    EXPECT_TRUE(body_is(L"page"));
    EXPECT_EQ(send(WEASEL_IPC_TRAY_COMMAND, 4242), 1u);
    EXPECT_EQ(send(WEASEL_IPC_END_SESSION, 0), 71u);
    EXPECT_EQ(send(WEASEL_IPC_SHUTDOWN_SERVER, 0, 0), 0u);
    completed = true;
  });

  EXPECT_EQ(weasel::test::run_mock_server(server, handler), 0);
  client.join();
  EXPECT_EQ(handler.calls,
            (std::vector<std::string>{
                "start", "echo", "key", "focus_in", "position", "focus_out",
                "maintenance_start", "maintenance_end", "commit", "clear",
                "select", "highlight", "page", "tray", "end"}));
  EXPECT_TRUE(::DestroyWindow(hwnd));
}

namespace {
class StopCallbackHandler final : public weasel::test::mock_handler {
 public:
  std::uint32_t handle(const weasel_native_request& request) override {
    EXPECT_EQ(request.command_id, WEASEL_IPC_FOCUS_IN);
    ::SetEvent(entered);
    if (::WaitForSingleObject(release, 4000) != WAIT_OBJECT_0)
      return 0;
    DWORD_PTR result = 0;
    // This synchronously calls the UI thread after cancellation started.
    sent.store(::SendMessageTimeoutW(hwnd, WM_COMMAND, 4243, 0,
                                     SMTO_ABORTIFHUNG, 2000, &result) != 0);
    return 0;
  }
  HWND hwnd = nullptr;
  HANDLE entered = nullptr;
  HANDLE release = nullptr;
  std::atomic_bool sent{false};
};

bool wait_for_pipe(const std::wstring& name) {
  for (int attempt = 0; attempt < 100; ++attempt) {
    if (::WaitNamedPipeW(name.c_str(), 30))
      return true;
    std::this_thread::sleep_for(std::chrono::milliseconds(10));
  }
  return false;
}
}  // namespace

TEST(ServerDispatch, WindowThreadPumpsSentMessagesWhileStopping) {
  auto com = wil::CoInitializeEx(COINIT_APARTMENTTHREADED);
  const auto pipe = L"\\\\.\\pipe\\WeaselServerStopTest-" +
                    std::to_wstring(::GetCurrentProcessId());
  StopCallbackHandler handler;
  weasel::server_impl server(pipe);
  server.set_request_handler(&handler);
  const HWND hwnd = server.create_message_window(L"WeaselServerStopTestWindow");
  ASSERT_NE(hwnd, nullptr);
  wil::unique_handle entered(::CreateEventW(nullptr, TRUE, FALSE, nullptr));
  wil::unique_handle release(::CreateEventW(nullptr, TRUE, FALSE, nullptr));
  wil::unique_handle finished(::CreateEventW(nullptr, TRUE, FALSE, nullptr));
  ASSERT_TRUE(entered && release && finished);
  handler.hwnd = hwnd;
  handler.entered = entered.get();
  handler.release = release.get();

  std::atomic_bool menu_called{false};
  weasel::CommandHandler menu = [&] {
    menu_called.store(true);
    return true;
  };
  server.add_menu_handler(4243, menu);
  std::atomic_bool posted_called{false};
  weasel::CommandHandler posted = [&] {
    posted_called.store(true);
    return true;
  };
  server.add_menu_handler(4244, posted);
  std::jthread watchdog([&] {
    if (::WaitForSingleObject(finished.get(), 10000) != WAIT_OBJECT_0)
      std::abort();
  });
  auto signal = wil::scope_exit([&] { ::SetEvent(finished.get()); });

  std::jthread client([&] {
    ASSERT_TRUE(wait_for_pipe(pipe));
    weasel::PipeChannel<weasel::PipeMessage> channel(pipe);
    ASSERT_TRUE(channel.Connect());
    weasel::PipeMessage msg{WEASEL_IPC_FOCUS_IN, 0, 17};
    try {
      channel.Transact(msg);
    } catch (DWORD) {
      // During cancellation the final reply may be interrupted; the
      // synchronous window callback and listener still must finish.
    }
  });

  std::jthread controller([&] {
    auto unblock = wil::scope_exit([&] {
      ::PostMessageW(hwnd, WM_CLOSE, 0, 0);
      ::SetEvent(release.get());
    });
    ASSERT_EQ(static_cast<DWORD>(WAIT_OBJECT_0),
              ::WaitForSingleObject(entered.get(), 3000));
    ASSERT_TRUE(wait_for_pipe(pipe));
    wil::unique_hfile idle(::CreateFileW(pipe.c_str(),
                                         GENERIC_READ | GENERIC_WRITE, 0,
                                         nullptr, OPEN_EXISTING, 0, nullptr));
    ASSERT_TRUE(idle);
    DWORD mode = PIPE_READMODE_MESSAGE | PIPE_NOWAIT;
    ASSERT_TRUE(::SetNamedPipeHandleState(idle.get(), &mode, nullptr, nullptr));

    // A theme notification on the UI thread must use try-lock, not wait
    // for the engine callback that is currently blocked on release.
    DWORD_PTR result = 0;
    EXPECT_NE(::SendMessageTimeoutW(hwnd, WM_SETTINGCHANGE, 0, 0,
                                    SMTO_ABORTIFHUNG, 1000, &result),
              0);
    ASSERT_TRUE(::PostMessageW(hwnd, WM_CLOSE, 0, 0));
    bool stopped = false;
    for (int attempt = 0; attempt < 200; ++attempt) {
      DWORD reply = 0, bytes = 0;
      if (::ReadFile(idle.get(), &reply, sizeof(reply), &bytes, nullptr))
        break;
      const auto error = ::GetLastError();
      if (error == ERROR_BROKEN_PIPE || error == ERROR_PIPE_NOT_CONNECTED) {
        stopped = true;
        break;
      }
      if (error != ERROR_NO_DATA)
        break;
      std::this_thread::sleep_for(std::chrono::milliseconds(10));
    }
    // Observing the idle peer close proves the listener has begun its stop.
    // Only then allow the first worker to send a synchronous window message.
    EXPECT_TRUE(stopped);
    // A posted command must stay queued while Rust waits for sent messages.
    EXPECT_TRUE(::PostMessageW(hwnd, WM_COMMAND, 4244, 0));
    ::SetEvent(release.get());
  });

  EXPECT_EQ(weasel::test::run_mock_server(server, handler), 0);
  controller.join();
  client.join();
  EXPECT_TRUE(handler.sent.load());
  EXPECT_TRUE(menu_called.load());
  EXPECT_FALSE(posted_called.load());
  MSG queued{};
  EXPECT_TRUE(::PeekMessageW(&queued, hwnd, WM_COMMAND, WM_COMMAND, PM_REMOVE));
  EXPECT_EQ(queued.wParam, 4244u);
  EXPECT_TRUE(::DestroyWindow(hwnd));
}

// These FFI routes are deliberately non-IPC effects, so this test does not
// contact the user's running service.
TEST(ServerDispatch, StartupDirectoryRoutesMatchNativeAbi) {
  constexpr std::wstring_view user = L"/userdir";
  constexpr std::wstring_view install = L"/weaseldir";
  EXPECT_EQ(weasel_server_startup(user.data(), user.size(), 40013, 40014),
            weasel_startup_next::OpenUserDirectory);
  EXPECT_EQ(weasel_server_startup(install.data(), install.size(), 40013, 40014),
            weasel_startup_next::OpenInstallDirectory);
  EXPECT_EQ(weasel_server_startup(nullptr, 0, 40013, 40014),
            weasel_startup_next::Failed);
}

TEST(ServerDispatch, ListenerFailureStopsNativeLoop) {
  auto com = wil::CoInitializeEx(COINIT_APARTMENTTHREADED);
  // Invalid UTF-16 pipe name is deliberately rejected by the Rust listener.
  const std::wstring invalid{L'a', wchar_t{}, L'b'};
  weasel::test::mock_handler handler;
  weasel::server_impl server(invalid);
  const HWND hwnd =
      server.create_message_window(L"WeaselServerListenerFailureTestWindow");
  ASSERT_NE(hwnd, nullptr);
  wil::unique_handle finished(::CreateEventW(nullptr, TRUE, FALSE, nullptr));
  ASSERT_TRUE(finished);
  std::jthread watchdog([&] {
    if (::WaitForSingleObject(finished.get(), 5000) != WAIT_OBJECT_0)
      std::abort();
  });
  auto signal = wil::scope_exit([&] { ::SetEvent(finished.get()); });
  EXPECT_EQ(weasel::test::run_mock_server(server, handler), 0);
  EXPECT_TRUE(::DestroyWindow(hwnd));
}

TEST(ServerDispatch, CloseBeforeAcceptAndRunAgain) {
  auto com = wil::CoInitializeEx(COINIT_APARTMENTTHREADED);
  const auto pipe = L"\\\\.\\pipe\\WeaselServerEarlyCloseTest-" +
                    std::to_wstring(::GetCurrentProcessId());
  weasel::test::mock_handler handler;
  weasel::server_impl server(pipe);
  const HWND hwnd =
      server.create_message_window(L"WeaselServerEarlyCloseTestWindow");
  ASSERT_NE(hwnd, nullptr);
  wil::unique_handle finished(::CreateEventW(nullptr, TRUE, FALSE, nullptr));
  ASSERT_TRUE(finished);
  std::jthread watchdog([&] {
    if (::WaitForSingleObject(finished.get(), 5000) != WAIT_OBJECT_0)
      std::abort();
  });
  auto signal = wil::scope_exit([&] { ::SetEvent(finished.get()); });
  for (int repetition = 0; repetition < 5; ++repetition) {
    ASSERT_TRUE(::PostMessageW(hwnd, WM_CLOSE, 0, 0));
    EXPECT_EQ(weasel::test::run_mock_server(server, handler), 0);
    // A stopped listener must not leave any pipe instances behind.
    EXPECT_FALSE(::WaitNamedPipeW(pipe.c_str(), 0));
    EXPECT_EQ(::GetLastError(), static_cast<DWORD>(ERROR_FILE_NOT_FOUND));
  }
  EXPECT_TRUE(::DestroyWindow(hwnd));
}

TEST(ServerDispatch, NativeAsciiCommandDefersWhileDispatchGateIsBusy) {
  auto com = wil::CoInitializeEx(COINIT_APARTMENTTHREADED);
  class Handler final : public weasel::test::mock_handler {
   public:
    std::uint32_t handle(const weasel_native_request& request) override {
      EXPECT_EQ(request.command_id, WEASEL_IPC_FOCUS_IN);
      ::SetEvent(entered);
      EXPECT_EQ(::WaitForSingleObject(release, 5000), WAIT_OBJECT_0);
      return 0;
    }
    void set_ascii_mode(DWORD id, bool value) override {
      EXPECT_EQ(id, 17u);
      EXPECT_TRUE(value);
      ::SetEvent(applied);
    }
    HANDLE entered = nullptr;
    HANDLE release = nullptr;
    HANDLE applied = nullptr;
  } handler;
  wil::unique_handle entered(::CreateEventW(nullptr, TRUE, FALSE, nullptr));
  wil::unique_handle release(::CreateEventW(nullptr, TRUE, FALSE, nullptr));
  wil::unique_handle applied(::CreateEventW(nullptr, TRUE, FALSE, nullptr));
  wil::unique_handle finished(::CreateEventW(nullptr, TRUE, FALSE, nullptr));
  ASSERT_TRUE(entered && release && applied && finished);
  handler.entered = entered.get();
  handler.release = release.get();
  handler.applied = applied.get();
  const auto pipe = L"\\\\.\\pipe\\WeaselNativeAsciiGateTest-" +
                    std::to_wstring(::GetCurrentProcessId());
  weasel::server_impl server(pipe);
  server.set_request_handler(&handler);
  const HWND hwnd =
      server.create_message_window(L"WeaselNativeAsciiGateTestWindow");
  ASSERT_NE(hwnd, nullptr);
  std::jthread watchdog([&] {
    if (::WaitForSingleObject(finished.get(), 10000) != WAIT_OBJECT_0)
      std::abort();
  });
  auto signal = wil::scope_exit([&] { ::SetEvent(finished.get()); });
  std::jthread client([&] {
    ASSERT_TRUE(wait_for_pipe(pipe));
    weasel::PipeChannel<weasel::PipeMessage> channel(pipe);
    ASSERT_TRUE(channel.Connect());
    weasel::PipeMessage message{WEASEL_IPC_FOCUS_IN, 0, 17};
    EXPECT_EQ(channel.Transact(message), 0u);
  });
  std::jthread controller([&] {
    auto unblock = wil::scope_exit([&] {
      ::SetEvent(release.get());
      ::PostMessageW(hwnd, WM_CLOSE, 0, 0);
    });
    ASSERT_EQ(::WaitForSingleObject(entered.get(), 3000), WAIT_OBJECT_0);
    DWORD_PTR result = 0;
    ASSERT_NE(::SendMessageTimeoutW(hwnd, WM_COMMAND, 40013, 17,
                                    SMTO_ABORTIFHUNG, 1000, &result),
              0);
    EXPECT_EQ(::WaitForSingleObject(applied.get(), 0), WAIT_TIMEOUT);
    ::SetEvent(release.get());
    EXPECT_EQ(::WaitForSingleObject(applied.get(), 3000), WAIT_OBJECT_0);
  });
  EXPECT_EQ(weasel::test::run_mock_server(server, handler), 0);
  controller.join();
  client.join();
  EXPECT_TRUE(::DestroyWindow(hwnd));
}
