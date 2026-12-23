#include "stdafx.h"
#include <boost/detail/lightweight_test.hpp>
#include <WeaselPipeServer.h>
#include <chrono>
#include <cstdlib>
#include <string_view>
#include <thread>

void test_pipe_lifecycle() {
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
    listener.request_stop();
    // Fail the test rather than hanging CI if shutdown is not cancellable.
    const DWORD wait = ::WaitForSingleObject(listener.native_handle(), 3000);
    BOOST_TEST_EQ(static_cast<DWORD>(WAIT_OBJECT_0), wait);
    if (wait != WAIT_OBJECT_0)
      std::abort();
    listener.join();
  };
  bool ready = false;
  for (int attempt = 0; attempt < 100; ++attempt) {
    if (::WaitNamedPipeW(name.c_str(), 30)) {
      ready = true;
      break;
    }
    std::this_thread::sleep_for(std::chrono::milliseconds(10));
  }
  BOOST_TEST(ready);
  if (!ready) {
    stop_and_join();
    return;
  }

  // Both clients retain their own connection and buffer, even on one thread.
  weasel::PipeChannel<weasel::PipeMessage> first(name), second(name);
  BOOST_TEST(first.Connect());
  BOOST_TEST(second.Connect());
  weasel::PipeMessage a{WEASEL_IPC_START_SESSION, 101, 0};
  weasel::PipeMessage b{WEASEL_IPC_START_SESSION, 202, 0};
  first << L"候選甲";
  second << L"候選乙";
  BOOST_TEST_EQ(101u, first.Transact(a));
  BOOST_TEST_EQ(202u, second.Transact(b));
  weasel::ResponseHandler read_first = [](LPWSTR body, DWORD) {
    return std::wstring_view(body) == L"候選甲";
  };
  weasel::ResponseHandler read_second = [](LPWSTR body, DWORD) {
    return std::wstring_view(body) == L"候選乙";
  };
  BOOST_TEST(first.HandleResponseData(read_first));
  BOOST_TEST(second.HandleResponseData(read_second));
  // The legacy synchronous Win32 client must still speak the same wire format.
  BOOST_TEST(::WaitNamedPipeW(name.c_str(), 1000));
  wil::unique_hfile raw(::CreateFileW(name.c_str(),
                                      GENERIC_READ | GENERIC_WRITE, 0, nullptr,
                                      OPEN_EXISTING, 0, nullptr));
  BOOST_TEST(static_cast<bool>(raw));
  DWORD mode = PIPE_READMODE_MESSAGE;
  BOOST_TEST(::SetNamedPipeHandleState(raw.get(), &mode, nullptr, nullptr));
  const weasel::PipeMessage legacy{WEASEL_IPC_ECHO, 303, 0};
  DWORD bytes = 0;
  BOOST_TEST(::WriteFile(raw.get(), &legacy, sizeof(legacy), &bytes, nullptr));
  BOOST_TEST_EQ(static_cast<DWORD>(sizeof(legacy)), bytes);
  DWORD reply = 0;
  BOOST_TEST(::ReadFile(raw.get(), &reply, sizeof(reply), &bytes, nullptr));
  BOOST_TEST_EQ(static_cast<DWORD>(sizeof(reply)), bytes);
  BOOST_TEST_EQ(303u, reply);

  weasel::PipeMessage echo{WEASEL_IPC_ECHO, 111, 0};
  BOOST_TEST_EQ(111u, first.Transact(echo));
  BOOST_TEST(!first.HandleResponseData(read_first));

  // Neither client closes: cancellation must unblock both worker reads and
  // the listener's pending ConnectNamedPipe.
  stop_and_join();
}

// Shutdown replies must remain readable even after the server has closed its
// end. In particular, do not rely on FlushFileBuffers blocking on a peer.
void test_pipe_shutdown_reply() {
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
  bool ready = false;
  for (int attempt = 0; attempt < 100; ++attempt) {
    if (::WaitNamedPipeW(name.c_str(), 30)) {
      ready = true;
      break;
    }
    std::this_thread::sleep_for(std::chrono::milliseconds(10));
  }
  BOOST_TEST(ready);
  if (!ready) {
    stop.request_stop();
    listener.join();
    return;
  }
  wil::unique_hfile raw(::CreateFileW(name.c_str(),
                                      GENERIC_READ | GENERIC_WRITE, 0, nullptr,
                                      OPEN_EXISTING, 0, nullptr));
  BOOST_TEST(static_cast<bool>(raw));
  weasel::PipeMessage request{WEASEL_IPC_SHUTDOWN_SERVER, 404, 0};
  DWORD bytes = 0;
  BOOST_TEST(
      ::WriteFile(raw.get(), &request, sizeof(request), &bytes, nullptr));
  const DWORD wait = ::WaitForSingleObject(listener.native_handle(), 3000);
  BOOST_TEST_EQ(static_cast<DWORD>(WAIT_OBJECT_0), wait);
  if (wait != WAIT_OBJECT_0)
    std::abort();
  listener.join();
  DWORD reply = 0;
  BOOST_TEST(::ReadFile(raw.get(), &reply, sizeof(reply), &bytes, nullptr));
  BOOST_TEST_EQ(static_cast<DWORD>(sizeof(reply)), bytes);
  BOOST_TEST_EQ(404u, reply);
}
