#include <windows.h>
#include "../test-common/ipc/legacy_protocol.h"
#include <wil/resource.h>
#include <gtest/gtest.h>
#include "pipe_fixture.h"
#include <ipc/key_event.h>
#include <pipe_channel.h>
#include "../test-common/ipc/legacy_client.h"
#include <algorithm>
#include <iostream>
#include <mutex>
#include <array>
#include <atomic>
#include <chrono>
#include <cstdlib>
#include <string_view>
#include <thread>
import weasel.tsf.ipc_client;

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
  weasel::response_handler read_first = [](LPWSTR body, DWORD) {
    return std::wstring_view(body) == L"候選甲";
  };
  weasel::response_handler read_second = [](LPWSTR body, DWORD) {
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
  const weasel::response_handler valid_reply = [](LPWSTR text, DWORD) {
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

// A peer that is busy in an engine callback must not pin the caller's UI
// thread indefinitely. The expired connection is discarded, not replayed.
TEST(PipeLifecycle, DeadlineCancelsAndNeverReplaysARequest) {
  const auto name = L"\\\\.\\pipe\\WeaselIpcDeadline-" +
                    std::to_wstring(::GetCurrentProcessId());
  wil::unique_handle release(::CreateEventW(nullptr, TRUE, FALSE, nullptr));
  ASSERT_TRUE(release);
  std::atomic_uint delayed{0};
  TestListener listener(name,
                        [&](weasel::PipeMessage msg,
                            weasel::test::pipe_test_connection& connection) {
                          if (msg.wParam == 20) {
                            ++delayed;
                            ::WaitForSingleObject(release.get(), 1500);
                          }
                          connection.send(msg.wParam);
                        });
  auto unblock = wil::scope_exit([&] { ::SetEvent(release.get()); });
  ASSERT_TRUE(listener.Ready());
  weasel::PipeChannel<weasel::PipeMessage> client(name, 64 * 1024, 150);
  ASSERT_TRUE(client.Connect());
  weasel::PipeMessage slow{WEASEL_IPC_PROCESS_KEY_EVENT, 20, 1};
  const auto start = std::chrono::steady_clock::now();
  try {
    client.Transact(slow);
    ADD_FAILURE() << "Expected a bounded request timeout";
  } catch (DWORD error) {
    EXPECT_EQ(static_cast<DWORD>(ERROR_TIMEOUT), error);
  }
  EXPECT_LT(std::chrono::steady_clock::now() - start,
            std::chrono::milliseconds(1000));
  EXPECT_FALSE(client.Connected());
  EXPECT_EQ(1u, delayed.load());
  // Even before the delayed request is released, another connection works.
  weasel::PipeChannel<weasel::PipeMessage> fresh(name);
  weasel::PipeMessage echo{WEASEL_IPC_ECHO, 77, 0};
  EXPECT_EQ(77u, fresh.Transact(echo));
  ::SetEvent(release.get());
  EXPECT_EQ(77u, client.Transact(echo));
  EXPECT_EQ(1u, delayed.load());
}

TEST(PipeLifecycle, SlowSessionStartupHasItsOwnDeadline) {
  const auto name = L"\\\\.\\pipe\\WeaselIpcSessionDeadline-" +
                    std::to_wstring(::GetCurrentProcessId());
  TestListener listener(
      name, [&](weasel::PipeMessage msg,
                weasel::test::pipe_test_connection& connection) {
        if (msg.Msg == WEASEL_IPC_START_SESSION ||
            msg.Msg == WEASEL_IPC_PROCESS_KEY_EVENT)
          std::this_thread::sleep_for(std::chrono::milliseconds(700));
        connection.send(msg.wParam);
      });
  ASSERT_TRUE(listener.Ready());
  weasel::PipeChannel<weasel::PipeMessage> client(name);
  ASSERT_TRUE(client.Connect());
  weasel::PipeMessage start{WEASEL_IPC_START_SESSION, 17, 0};
  EXPECT_EQ(17u, client.Transact(start, 3000));
  EXPECT_TRUE(client.Connected());
  weasel::PipeMessage key{WEASEL_IPC_PROCESS_KEY_EVENT, 1, 17};
  try {
    client.Transact(key);
    ADD_FAILURE() << "ordinary input must retain its bounded deadline";
  } catch (DWORD error) {
    EXPECT_EQ(static_cast<DWORD>(ERROR_TIMEOUT), error);
  }
  EXPECT_FALSE(client.Connected());
}
TEST(PipeLifecycle, BusyConnectionHasATotalDeadline) {
  const auto name =
      L"\\\\.\\pipe\\WeaselIpcBusy-" + std::to_wstring(::GetCurrentProcessId());
  wil::unique_hfile server(
      ::CreateNamedPipeW(name.c_str(), PIPE_ACCESS_DUPLEX,
                         PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE | PIPE_WAIT,
                         1, 4096, 4096, 0, nullptr));
  ASSERT_TRUE(server);
  wil::unique_hfile occupied(::CreateFileW(name.c_str(),
                                           GENERIC_READ | GENERIC_WRITE, 0,
                                           nullptr, OPEN_EXISTING, 0, nullptr));
  ASSERT_TRUE(occupied);
  // Release the only instance eventually so a regression cannot hang forever.
  std::jthread release([&] {
    std::this_thread::sleep_for(std::chrono::milliseconds(1500));
    ::DisconnectNamedPipe(server.get());
  });
  weasel::PipeChannel<weasel::PipeMessage> client(name, 64 * 1024, 150);
  const auto start = std::chrono::steady_clock::now();
  EXPECT_FALSE(client.Connect());
  EXPECT_LT(std::chrono::steady_clock::now() - start,
            std::chrono::milliseconds(1000));
}

TEST(PipeLifecycle,
     ReadOnlyTimeoutResumesLoadedSessionAndClearsAbandonedInput) {
  const auto name = L"\\\\.\\pipe\\WeaselIpcProbeRecovery-" +
                    std::to_wstring(::GetCurrentProcessId());
  std::atomic_uint starts{0}, clears{0}, keys{0};
  std::atomic_bool delay_echo{false};
  TestListener listener(
      name, [&](weasel::PipeMessage msg,
                weasel::test::pipe_test_connection& connection) {
        switch (msg.Msg) {
          case WEASEL_IPC_START_SESSION:
            connection << L"action=status\n.\n";
            ++starts;
            connection.send(61);
            break;
          case WEASEL_IPC_ECHO:
            if (delay_echo.exchange(false))
              std::this_thread::sleep_for(std::chrono::milliseconds(700));
            connection.send(msg.lParam == 61 ? 61 : 0);
            break;
          case WEASEL_IPC_CLEAR_COMPOSITION:
            EXPECT_EQ(61u, msg.lParam);
            ++clears;
            connection.send(0);
            break;
          case WEASEL_IPC_PROCESS_KEY_EVENT:
            EXPECT_EQ(61u, msg.lParam);
            ++keys;
            connection << L"action=status\n.\n";
            connection.send(1);
            break;
          default:
            connection.send(0);
            break;
        }
      });
  ASSERT_TRUE(listener.Ready());
  weasel::ipc_client_impl client(name);
  ASSERT_TRUE(client.connect());
  client.start_session();
  ASSERT_TRUE(client.echo());
  delay_echo = true;
  EXPECT_FALSE(client.echo());
  EXPECT_EQ(static_cast<DWORD>(ERROR_TIMEOUT), client.last_transport_error());
  client.abandon_input();
  EXPECT_FALSE(client.connect());  // backoff, no cold session storm
  std::this_thread::sleep_for(std::chrono::milliseconds(300));
  ASSERT_TRUE(client.connect());
  client.start_session();
  ASSERT_TRUE(client.echo());
  EXPECT_TRUE(client.process_key_event(weasel::key_event(L'a', 0)));
  EXPECT_EQ(1u, starts.load());
  EXPECT_EQ(1u, clears.load());
  EXPECT_EQ(1u, keys.load());
}

TEST(PipeLifecycle, AmbiguousInputIsNeverReplayedAndOldSessionIsRetired) {
  const auto name = L"\\\\.\\pipe\\WeaselIpcKeyRecovery-" +
                    std::to_wstring(::GetCurrentProcessId());
  std::atomic_uint starts{0}, keys{0}, ends{0};
  TestListener listener(
      name, [&](weasel::PipeMessage msg,
                weasel::test::pipe_test_connection& connection) {
        switch (msg.Msg) {
          case WEASEL_IPC_START_SESSION:
            connection << L"action=status\n.\n";
            connection.send(70 + ++starts);
            break;
          case WEASEL_IPC_ECHO:
            connection.send(msg.lParam);
            break;
          case WEASEL_IPC_PROCESS_KEY_EVENT:
            ++keys;
            std::this_thread::sleep_for(std::chrono::milliseconds(700));
            connection.send(1);
            break;
          case WEASEL_IPC_END_SESSION:
            if (msg.lParam == 71)
              ++ends;
            connection.send(0);
            break;
          default:
            connection.send(0);
        }
      });
  ASSERT_TRUE(listener.Ready());
  weasel::ipc_client_impl client(name);
  ASSERT_TRUE(client.connect());
  client.start_session();
  ASSERT_TRUE(client.echo());
  EXPECT_FALSE(client.process_key_event(weasel::key_event(L'a', 0)));
  EXPECT_FALSE(client.has_session());
  std::this_thread::sleep_for(std::chrono::milliseconds(300));
  ASSERT_TRUE(client.connect());
  client.start_session();
  ASSERT_TRUE(client.echo());
  EXPECT_EQ(2u, starts.load());
  EXPECT_EQ(1u, ends.load());
  EXPECT_EQ(1u, keys.load());
}

TEST(PipeLifecycle, ExpiredDeadlineAcceptsAlreadyBufferedReplyBody) {
  const auto name = L"\\\\.\\pipe\\WeaselIpcBufferedReply-" +
                    std::to_wstring(::GetCurrentProcessId());
  wil::unique_handle sent(::CreateEventW(nullptr, TRUE, FALSE, nullptr));
  ASSERT_TRUE(sent);
  TestListener listener(name,
                        [&](weasel::PipeMessage msg,
                            weasel::test::pipe_test_connection& connection) {
                          connection << L"action=status\n.\n";
                          connection.send(msg.wParam);
                          ::SetEvent(sent.get());
                        });
  ASSERT_TRUE(listener.Ready());
  weasel::PipeChannel<weasel::PipeMessage> client(name, 64 * 1024, 100);
  ASSERT_TRUE(client.Connect());
  weasel::PipeMessage request{WEASEL_IPC_PROCESS_KEY_EVENT, 42, 1};
  client.Send(request);
  ASSERT_EQ(WAIT_OBJECT_0, ::WaitForSingleObject(sent.get(), 1000));
  std::this_thread::sleep_for(std::chrono::milliseconds(150));
  // Emulate a host thread that could not run until after the deadline. The
  // complete acknowledged reply (including UTF-16 data) is already queued.
  EXPECT_EQ(42u, client.Receive());
  EXPECT_TRUE(client.has_response_data());
  EXPECT_STREQ(L"action=status\n.\n",
               reinterpret_cast<const wchar_t*>(client.ReceiveBuffer()));
  EXPECT_TRUE(client.Connected());
}

TEST(PipeLifecycle, ExpiredDeadlineDoesNotWaitForMissingReply) {
  const auto name = L"\\\\.\\pipe\\WeaselIpcMissingReply-" +
                    std::to_wstring(::GetCurrentProcessId());
  wil::unique_handle release(::CreateEventW(nullptr, TRUE, FALSE, nullptr));
  ASSERT_TRUE(release);
  TestListener listener(name,
                        [&](weasel::PipeMessage msg,
                            weasel::test::pipe_test_connection& connection) {
                          ::WaitForSingleObject(release.get(), 1000);
                          connection.send(msg.wParam);
                        });
  auto unblock = wil::scope_exit([&] { ::SetEvent(release.get()); });
  ASSERT_TRUE(listener.Ready());
  weasel::PipeChannel<weasel::PipeMessage> client(name, 64 * 1024, 100);
  ASSERT_TRUE(client.Connect());
  weasel::PipeMessage request{WEASEL_IPC_PROCESS_KEY_EVENT, 42, 1};
  client.Send(request);
  std::this_thread::sleep_for(std::chrono::milliseconds(150));
  const auto start = std::chrono::steady_clock::now();
  try {
    client.Receive();
    ADD_FAILURE() << "unavailable reply must still time out";
  } catch (DWORD error) {
    EXPECT_EQ(static_cast<DWORD>(ERROR_TIMEOUT), error);
  }
  EXPECT_LT(std::chrono::steady_clock::now() - start,
            std::chrono::milliseconds(100));
  EXPECT_FALSE(client.Connected());
}
namespace {
template <class Client>
std::vector<long long> measure_client(const std::wstring& name,
                                      int keys,
                                      int cold,
                                      std::vector<long long>& cold_times) {
  using Clock = std::chrono::steady_clock;
  const auto micros = [](auto start) {
    return std::chrono::duration_cast<std::chrono::microseconds>(Clock::now() -
                                                                 start)
        .count();
  };
  Client client(name);
  std::vector<long long> warm;
  for (int i = 0; i < cold; ++i) {
    const auto start = Clock::now();
    EXPECT_TRUE(client.connect());
    client.start_session();
    EXPECT_TRUE(client.has_session());
    cold_times.push_back(micros(start));
    client.end_session();
    client.disconnect();
  }
  EXPECT_TRUE(client.connect());
  client.start_session();
  EXPECT_TRUE(client.has_session());
  for (int i = 0; i < keys; ++i) {
    const auto start = Clock::now();
    EXPECT_TRUE(client.process_key_event(weasel::key_event(L'a', 0)));
    EXPECT_TRUE(client.get_response_data([](LPWSTR text, DWORD length) {
      return std::wstring_view(text, length)
          .starts_with(L"action=status\nstatus.ascii_mode=0\n.\n");
    }));
    warm.push_back(micros(start));
  }
  return warm;
}

void print_latency(std::string_view label, std::vector<long long> values) {
  std::ranges::sort(values);
  const auto percentile = [&](size_t p) {
    return values[(values.size() * p + 99) / 100 - 1];
  };
  std::cout << label << ",n=" << values.size() << ",p50_us=" << percentile(50)
            << ",p95_us=" << percentile(95) << ",p99_us=" << percentile(99)
            << ",max_us=" << values.back() << '\n';
}
}  // namespace

TEST(ClientMigration, BothClientsPreserveSessionProtocolAndReplyBody) {
  const auto name = L"\\\\.\\pipe\\WeaselClientMigration-" +
                    std::to_wstring(GetCurrentProcessId());
  std::mutex mutex;
  std::vector<weasel::PipeMessage> commands;
  std::vector<std::wstring> metadata;
  TestListener listener(
      name, [&](weasel::PipeMessage message,
                weasel::test::pipe_test_connection& connection) {
        {
          std::lock_guard lock(mutex);
          commands.push_back(message);
          if (message.Msg == WEASEL_IPC_START_SESSION)
            metadata.emplace_back(connection.receive_buffer());
        }
        if (message.Msg == WEASEL_IPC_START_SESSION)
          connection.send(71);
        else if (message.Msg == WEASEL_IPC_ECHO)
          connection.send(message.lParam);
        else if (message.Msg == WEASEL_IPC_PROCESS_KEY_EVENT) {
          connection << L"action=status\nstatus.ascii_mode=0\n.\n";
          connection.send(1);
        } else
          connection.send(0);
      });
  ASSERT_TRUE(listener.Ready());
  auto exercise = [&]<class Client>() {
    Client client(name);
    EXPECT_TRUE(client.connect());
    client.start_session();
    EXPECT_TRUE(client.has_session());
    EXPECT_TRUE(client.echo());
    client.focus_in();
    client.update_input_position(RECT{-2500, -30, -2499, 110});
    EXPECT_TRUE(client.process_key_event(weasel::key_event(L'a', 0)));
    EXPECT_TRUE(client.get_response_data([](LPWSTR text, DWORD count) {
      return std::wstring_view(text, count)
          .starts_with(L"action=status\nstatus.ascii_mode=0\n.\n");
    }));
    client.focus_out();
    EXPECT_FALSE(client.get_response_data([](LPWSTR, DWORD) { return true; }));
    client.select_candidate_on_current_page(3);
    client.highlight_candidate_on_current_page(2);
    client.change_page(true);
    client.commit_composition();
    client.clear_composition();
    client.tray_command(123);
    client.end_session();
    EXPECT_FALSE(client.has_session());
    client.disconnect();
  };
  exercise.template operator()<weasel::LegacyClient>();
  exercise.template operator()<weasel::ipc_client_impl>();
  listener.Stop();
  std::lock_guard lock(mutex);
  ASSERT_EQ(metadata.size(), 2u);
  EXPECT_EQ(metadata[0], metadata[1]);
  ASSERT_EQ(commands.size() % 2, 0u);
  ASSERT_GT(commands.size(), 0u);
  const auto count = commands.size() / 2;
  for (size_t i = 0; i < count; ++i) {
    EXPECT_EQ(commands[i].Msg, commands[i + count].Msg) << i;
    EXPECT_EQ(commands[i].wParam, commands[i + count].wParam) << i;
    EXPECT_EQ(commands[i].lParam, commands[i + count].lParam) << i;
  }
}

TEST(ClientMigration, DISABLED_ColdAndWarmAB) {
  const auto name = L"\\\\.\\pipe\\WeaselClientBenchmark-" +
                    std::to_wstring(GetCurrentProcessId());
  TestListener listener(
      name, [&](weasel::PipeMessage message,
                weasel::test::pipe_test_connection& connection) {
        if (message.Msg == WEASEL_IPC_START_SESSION)
          connection.send(73);
        else if (message.Msg == WEASEL_IPC_PROCESS_KEY_EVENT) {
          connection << L"action=status\nstatus.ascii_mode=0\n.\n";
          connection.send(1);
        } else
          connection.send(0);
      });
  ASSERT_TRUE(listener.Ready());
  for (int run = 0; run < 3; ++run) {
    std::vector<long long> old_cold, new_cold, old_warm, new_warm;
    if (run % 2 == 0) {
      old_warm =
          measure_client<weasel::LegacyClient>(name, 5000, 100, old_cold);
      new_warm =
          measure_client<weasel::ipc_client_impl>(name, 5000, 100, new_cold);
    } else {
      new_warm =
          measure_client<weasel::ipc_client_impl>(name, 5000, 100, new_cold);
      old_warm =
          measure_client<weasel::LegacyClient>(name, 5000, 100, old_cold);
    }
    print_latency("cpp_cold", std::move(old_cold));
    print_latency("rust_cold", std::move(new_cold));
    print_latency("cpp_warm", std::move(old_warm));
    print_latency("rust_warm", std::move(new_warm));
  }
}

TEST(ClientMigration, DISABLED_ContentionAB) {
  const auto name = L"\\\\.\\pipe\\WeaselClientStress-" +
                    std::to_wstring(GetCurrentProcessId());
  TestListener listener(
      name, [&](weasel::PipeMessage message,
                weasel::test::pipe_test_connection& connection) {
        if (message.Msg == WEASEL_IPC_START_SESSION)
          connection.send(75);
        else if (message.Msg == WEASEL_IPC_PROCESS_KEY_EVENT) {
          connection << L"action=status\nstatus.ascii_mode=0\n.\n";
          connection.send(1);
        } else
          connection.send(0);
      });
  ASSERT_TRUE(listener.Ready());
  const auto cores = GetActiveProcessorCount(ALL_PROCESSOR_GROUPS);
  std::cout << "logical_processors=" << cores << '\n';
  for (unsigned threads : {12u, 32u}) {
    std::vector<std::jthread> competitors;
    std::atomic_uint ready{0};
    for (unsigned i = 0; i < threads; ++i) {
      competitors.emplace_back([&](std::stop_token stop) {
        ready.fetch_add(1);
        while (!stop.stop_requested())
          std::atomic_signal_fence(std::memory_order_seq_cst);
      });
    }
    while (ready.load() < threads)
      std::this_thread::yield();
    for (int run = 0; run < 2; ++run) {
      std::vector<long long> old_cold, new_cold, old_warm, new_warm;
      if (run % 2 == 0) {
        old_warm =
            measure_client<weasel::LegacyClient>(name, 1500, 20, old_cold);
        new_warm =
            measure_client<weasel::ipc_client_impl>(name, 1500, 20, new_cold);
      } else {
        new_warm =
            measure_client<weasel::ipc_client_impl>(name, 1500, 20, new_cold);
        old_warm =
            measure_client<weasel::LegacyClient>(name, 1500, 20, old_cold);
      }
      std::cout << "competitors=" << threads << ",run=" << run << '\n';
      print_latency("cpp_cold", std::move(old_cold));
      print_latency("rust_cold", std::move(new_cold));
      print_latency("cpp_warm", std::move(old_warm));
      print_latency("rust_warm", std::move(new_warm));
    }
    for (auto& worker : competitors)
      worker.request_stop();
  }
}
