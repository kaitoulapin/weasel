#include <windows.h>
#include <wil/resource.h>
#include <gtest/gtest.h>
#include "pipe_fixture.h"
#include <PipeChannel.h>
#include <array>
#include <atomic>
#include <chrono>
#include <cstdlib>
#include <string_view>
#include <thread>

TEST(PipeLifecycle, IndependentClientsAndCancellation) {
  const auto name =
      L"\\\\.\\pipe\\WeaselIpcTest-" + std::to_wstring(::GetCurrentProcessId());
  weasel::test::pipe_test_server server(
      name, weasel::test::pipe_security::system_default);
  std::jthread listener([&](std::stop_token stop) {
    server.listen(stop, [](weasel::PipeMessage msg,
                           weasel::test::pipe_test_connection& connection) {
      DWORD result = msg.wParam;
      if (msg.Msg == WEASEL_IPC_START_SESSION) {
        const auto* body = connection.receive_buffer();
        const std::wstring echoed(body);
        connection << echoed;
      }
      connection.send(result);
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
  weasel::test::pipe_test_server server(
      name, weasel::test::pipe_security::system_default);
  std::stop_source stop;
  std::jthread listener([&](std::stop_token token) {
    std::stop_callback cancel(token, [&] { stop.request_stop(); });
    server.listen(stop.get_token(),
                  [&](weasel::PipeMessage msg,
                      weasel::test::pipe_test_connection& connection) {
                    DWORD reply = msg.wParam;
                    connection.send(reply);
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

namespace {
class TestListener {
 public:
  TestListener(std::wstring name,
               weasel::test::pipe_test_server::server_handler handler,
               weasel::test::pipe_security security =
                   weasel::test::pipe_security::system_default)
      : name_(std::move(name)),
        server_(name_, security),
        listener_([this, handler = std::move(handler)](std::stop_token stop) {
          server_.listen(stop, handler);
        }) {}

  ~TestListener() { Stop(); }

  bool Ready() const {
    for (int attempt = 0; attempt < 100; ++attempt) {
      if (::WaitNamedPipeW(name_.c_str(), 30))
        return true;
      std::this_thread::sleep_for(std::chrono::milliseconds(10));
    }
    return false;
  }

  void Stop() {
    if (!listener_.joinable())
      return;
    listener_.request_stop();
    const DWORD wait = ::WaitForSingleObject(listener_.native_handle(), 3000);
    EXPECT_EQ(static_cast<DWORD>(WAIT_OBJECT_0), wait);
    if (wait != WAIT_OBJECT_0)
      std::abort();
    listener_.join();
  }

 private:
  std::wstring name_;
  weasel::test::pipe_test_server server_;
  std::jthread listener_;
};

wil::unique_hfile connect_raw(const std::wstring& name) {
  wil::unique_hfile pipe(::CreateFileW(name.c_str(),
                                       GENERIC_READ | GENERIC_WRITE, 0, nullptr,
                                       OPEN_EXISTING, 0, nullptr));
  if (pipe) {
    DWORD mode = PIPE_READMODE_MESSAGE;
    if (!::SetNamedPipeHandleState(pipe.get(), &mode, nullptr, nullptr))
      pipe.reset();
  }
  return pipe;
}
}  // namespace

TEST(PipeLifecycle, MalformedPeerIsolationAndClientReconnect) {
  const auto name = L"\\\\.\\pipe\\WeaselIpcReconnect-" +
                    std::to_wstring(::GetCurrentProcessId());
  const auto handler = [](weasel::PipeMessage msg,
                          weasel::test::pipe_test_connection& connection) {
    if (msg.wParam == 909) {
      // An oversized response must keep the acknowledgement but not send
      // a partial archive, and must not contaminate the next response.
      connection << std::wstring(32 * 1024, L'X');
    } else {
      connection << L"候選😀";
    }
    connection.send(msg.wParam);
  };
  weasel::PipeChannel<weasel::PipeMessage> client(name);
  weasel::PipeMessage echo{WEASEL_IPC_ECHO, 303, 0};
  const weasel::ResponseHandler valid_reply = [](LPWSTR text, DWORD) {
    return std::wstring_view(text) == L"候選😀";
  };
  {
    TestListener listener(name, handler, weasel::test::pipe_security::weasel);
    ASSERT_TRUE(listener.Ready());
    ASSERT_TRUE(client.Connect());
    ASSERT_EQ(303u, client.Transact(echo));
    EXPECT_TRUE(client.HandleResponseData(valid_reply));

    weasel::PipeMessage overflow{WEASEL_IPC_ECHO, 909, 0};
    EXPECT_EQ(909u, client.Transact(overflow));
    EXPECT_FALSE(client.HandleResponseData(valid_reply));
    EXPECT_EQ(303u, client.Transact(echo));
    EXPECT_TRUE(client.HandleResponseData(valid_reply));

    ASSERT_TRUE(::WaitNamedPipeW(name.c_str(), 1000));
    auto raw = connect_raw(name);
    ASSERT_TRUE(raw);
    const std::array<DWORD, 3> unknown{0xffffffffu, 0, 0};
    DWORD bytes = 0;
    ASSERT_TRUE(::WriteFile(raw.get(), unknown.data(), sizeof(unknown), &bytes,
                            nullptr));
    DWORD reply = 1;
    ASSERT_TRUE(::ReadFile(raw.get(), &reply, sizeof(reply), &bytes, nullptr));
    EXPECT_EQ(0u, reply);

    // Odd UTF-16 data is invalid; the Rust worker must close only this peer.
    const std::array<std::uint8_t, 13> malformed{2, 0x80};
    DWORD mode = PIPE_READMODE_MESSAGE | PIPE_NOWAIT;
    ASSERT_TRUE(::SetNamedPipeHandleState(raw.get(), &mode, nullptr, nullptr));
    ASSERT_TRUE(::WriteFile(raw.get(), malformed.data(), sizeof(malformed),
                            &bytes, nullptr));
    bool disconnected = false;
    for (int attempt = 0; attempt < 100; ++attempt) {
      if (::ReadFile(raw.get(), &reply, sizeof(reply), &bytes, nullptr))
        break;
      const auto error = ::GetLastError();
      if (error == ERROR_BROKEN_PIPE || error == ERROR_PIPE_NOT_CONNECTED) {
        disconnected = true;
        break;
      }
      if (error != ERROR_NO_DATA)
        break;
      std::this_thread::sleep_for(std::chrono::milliseconds(10));
    }
    EXPECT_TRUE(disconnected);
    EXPECT_EQ(303u, client.Transact(echo));
    EXPECT_TRUE(client.HandleResponseData(valid_reply));
    listener.Stop();
  }
  {
    TestListener restarted(name, handler, weasel::test::pipe_security::weasel);
    ASSERT_TRUE(restarted.Ready());
    // No explicit reconnect: exercise the unchanged TSF transport's retry.
    EXPECT_EQ(303u, client.Transact(echo));
    EXPECT_TRUE(client.HandleResponseData(valid_reply));
  }
}

TEST(PipeLifecycle, CancellationWithUnreadLargeReplies) {
  const auto name = L"\\\\.\\pipe\\WeaselIpcPendingWrite-" +
                    std::to_wstring(::GetCurrentProcessId());
  wil::unique_handle second_started(
      ::CreateEventW(nullptr, TRUE, FALSE, nullptr));
  ASSERT_TRUE(second_started);
  const std::wstring payload(30 * 1024, L'X');
  std::atomic_uint requests{0};
  TestListener listener(name,
                        [&](weasel::PipeMessage msg,
                            weasel::test::pipe_test_connection& connection) {
                          connection << payload;
                          if (++requests == 2)
                            ::SetEvent(second_started.get());
                          connection.send(msg.wParam);
                        });
  ASSERT_TRUE(listener.Ready());
  auto raw = connect_raw(name);
  ASSERT_TRUE(raw);
  const weasel::PipeMessage request{WEASEL_IPC_ECHO, 404, 0};
  DWORD bytes = 0;
  for (int i = 0; i < 2; ++i)
    ASSERT_TRUE(
        ::WriteFile(raw.get(), &request, sizeof(request), &bytes, nullptr));
  ASSERT_EQ(static_cast<DWORD>(WAIT_OBJECT_0),
            ::WaitForSingleObject(second_started.get(), 3000));
  // The client has not consumed either ~60 KiB reply. Stopping must cancel
  // a waiting write as well as accept/read, without waiting for a flush.
  listener.Stop();
  EXPECT_EQ(requests.load(), 2u);
}
