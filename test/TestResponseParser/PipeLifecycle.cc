#include <windows.h>
#include <wil/resource.h>
#include <gtest/gtest.h>
#include <WeaselPipeServer.h>
#include <chrono>
#include <cstdlib>
#include <string_view>
#include <thread>

TEST(PipeLifecycle, IndependentClientsAndCancellation) {
  const auto name =
      L"\\\\.\\pipe\\WeaselIpcTest-" + std::to_wstring(::GetCurrentProcessId());
  weasel::PipeServer server(name, nullptr);
  std::jthread listener([&](std::stop_token stop) {
    server.Listen(
        stop, [](weasel::PipeMessage msg, weasel::PipeConnection& connection) {
          DWORD result = msg.wParam;
          if (msg.Msg == WEASEL_IPC_START_SESSION) {
            const auto* body =
                reinterpret_cast<const wchar_t*>(connection.ReceiveBuffer());
            const std::wstring echoed(body);
            connection << echoed;
          }
          connection.Send(result);
        });
  });

  auto stop_and_join = [&] {
    if (!listener.joinable())
      return;
    listener.request_stop();
    // Fail the test rather than hanging CI if shutdown is not cancellable.
    const DWORD wait = ::WaitForSingleObject(listener.native_handle(), 3000);
    EXPECT_EQ(static_cast<DWORD>(WAIT_OBJECT_0), wait);
    if (wait != WAIT_OBJECT_0)
      std::abort();
    listener.join();
  };
  const auto cleanup = wil::scope_exit([&] { stop_and_join(); });
  bool ready = false;
  for (int attempt = 0; attempt < 100; ++attempt) {
    if (::WaitNamedPipeW(name.c_str(), 30)) {
      ready = true;
      break;
    }
    std::this_thread::sleep_for(std::chrono::milliseconds(10));
  }
  ASSERT_TRUE(ready);

  // Both clients retain their own connection and buffer, even on one thread.
  weasel::PipeChannel<weasel::PipeMessage> first(name), second(name);
  ASSERT_TRUE(first.Connect());
  ASSERT_TRUE(second.Connect());
  weasel::PipeMessage a{WEASEL_IPC_START_SESSION, 101, 0};
  weasel::PipeMessage b{WEASEL_IPC_START_SESSION, 202, 0};
  first << L"候選甲";
  second << L"候選乙";
  EXPECT_EQ(101u, first.Transact(a));
  EXPECT_EQ(202u, second.Transact(b));
  weasel::ResponseHandler read_first = [](LPWSTR body, DWORD) {
    return std::wstring_view(body) == L"候選甲";
  };
  weasel::ResponseHandler read_second = [](LPWSTR body, DWORD) {
    return std::wstring_view(body) == L"候選乙";
  };
  EXPECT_TRUE(first.HandleResponseData(read_first));
  EXPECT_TRUE(second.HandleResponseData(read_second));
  // The legacy synchronous Win32 client must still speak the same wire format.
  ASSERT_TRUE(::WaitNamedPipeW(name.c_str(), 1000));
  wil::unique_hfile raw(::CreateFileW(name.c_str(),
                                      GENERIC_READ | GENERIC_WRITE, 0, nullptr,
                                      OPEN_EXISTING, 0, nullptr));
  ASSERT_TRUE(raw);
  DWORD mode = PIPE_READMODE_MESSAGE;
  ASSERT_TRUE(::SetNamedPipeHandleState(raw.get(), &mode, nullptr, nullptr));
  const weasel::PipeMessage legacy{WEASEL_IPC_ECHO, 303, 0};
  DWORD bytes = 0;
  ASSERT_TRUE(::WriteFile(raw.get(), &legacy, sizeof(legacy), &bytes, nullptr));
  EXPECT_EQ(static_cast<DWORD>(sizeof(legacy)), bytes);
  DWORD reply = 0;
  EXPECT_TRUE(::ReadFile(raw.get(), &reply, sizeof(reply), &bytes, nullptr));
  EXPECT_EQ(static_cast<DWORD>(sizeof(reply)), bytes);
  EXPECT_EQ(303u, reply);

  weasel::PipeMessage echo{WEASEL_IPC_ECHO, 111, 0};
  EXPECT_EQ(111u, first.Transact(echo));
  EXPECT_TRUE(!first.HandleResponseData(read_first));

  // Neither client closes: cancellation must unblock both worker reads and
  // the listener's pending ConnectNamedPipe.
  stop_and_join();
}

// Shutdown replies must remain readable even after the server has closed its
// end. In particular, do not rely on FlushFileBuffers blocking on a peer.
TEST(PipeLifecycle, ShutdownReplyRemainsReadable) {
  const auto name = L"\\\\.\\pipe\\WeaselIpcShutdown-" +
                    std::to_wstring(::GetCurrentProcessId());
  weasel::PipeServer server(name, nullptr);
  std::stop_source stop;
  std::jthread listener([&](std::stop_token token) {
    std::stop_callback cancel(token, [&] { stop.request_stop(); });
    server.Listen(stop.get_token(), [&](weasel::PipeMessage msg,
                                        weasel::PipeConnection& connection) {
      DWORD reply = msg.wParam;
      connection.Send(reply);
      stop.request_stop();
    });
  });
  auto join_listener = [&] {
    if (!listener.joinable())
      return;
    const DWORD wait = ::WaitForSingleObject(listener.native_handle(), 3000);
    EXPECT_EQ(static_cast<DWORD>(WAIT_OBJECT_0), wait);
    if (wait != WAIT_OBJECT_0)
      std::abort();
    listener.join();
  };
  const auto cleanup = wil::scope_exit([&] {
    if (listener.joinable()) {
      stop.request_stop();
      join_listener();
    }
  });
  bool ready = false;
  for (int attempt = 0; attempt < 100; ++attempt) {
    if (::WaitNamedPipeW(name.c_str(), 30)) {
      ready = true;
      break;
    }
    std::this_thread::sleep_for(std::chrono::milliseconds(10));
  }
  ASSERT_TRUE(ready);
  wil::unique_hfile raw(::CreateFileW(name.c_str(),
                                      GENERIC_READ | GENERIC_WRITE, 0, nullptr,
                                      OPEN_EXISTING, 0, nullptr));
  ASSERT_TRUE(raw);
  weasel::PipeMessage request{WEASEL_IPC_SHUTDOWN_SERVER, 404, 0};
  DWORD bytes = 0;
  ASSERT_TRUE(
      ::WriteFile(raw.get(), &request, sizeof(request), &bytes, nullptr));
  join_listener();
  DWORD reply = 0;
  EXPECT_TRUE(::ReadFile(raw.get(), &reply, sizeof(reply), &bytes, nullptr));
  EXPECT_EQ(static_cast<DWORD>(sizeof(reply)), bytes);
  EXPECT_EQ(404u, reply);
}
