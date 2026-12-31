// ipc_console.cc : Defines the entry point for the console application.
//

#include <windows.h>
#include <ipc/key_event.h>
#include "../test-common/ipc/legacy_protocol.h"
#include <tchar.h>
#include <shellapi.h>
#include <cstdio>
#include <wil/resource.h>
#include "../test-common/ipc/mock_server.h"

import std;
import weasel.tsf.ipc_client;

int console_main();
int client_main();
int server_main();

// usage: test-ipc-manual.exe [/start | /stop | /console]

int _tmain(int argc, _TCHAR* argv[]) {
  if (argc == 1)  // no args
  {
    return client_main();
  } else if (argc > 1 && !wcscmp(L"/start", argv[1])) {
    return server_main();
  } else if (argc > 1 && !wcscmp(L"/stop", argv[1])) {
    weasel::ipc_client client;
    if (!client.connect()) {
      std::cerr << "server not running." << std::endl;
      return 0;
    }
    client.shutdown_server();
    return 0;
  } else if (argc > 1 && !wcscmp(L"/console", argv[1])) {
    return console_main();
    return 0;
  }

  return -1;
}

bool launch_server() {
  const auto ret = reinterpret_cast<INT_PTR>(ShellExecuteW(
      NULL, L"open", L"test-ipc-manual.exe", L"/start", NULL, SW_NORMAL));
  if (ret <= 32) {
    std::cerr << "failed to launch server." << std::endl;
    return false;
  }
  return true;
}

bool read_buffer(LPWSTR buffer, UINT length, LPWSTR dest) {
  std::wispanstream bs(std::span{buffer, length});
  bs.read(dest, legacy_ipc_buffer_length);
  return bs.good();
}

const char* wcstomb(const wchar_t* wcs) {
  const int buffer_len = 8192;
  static char buffer[buffer_len];
  WideCharToMultiByte(CP_OEMCP, NULL, wcs, -1, buffer, buffer_len, NULL, FALSE);
  return buffer;
}

int console_main() {
  weasel::ipc_client client;
  if (!client.connect()) {
    std::cerr << "failed to connect to server." << std::endl;
    return -2;
  }
  client.start_session();
  if (!client.echo()) {
    std::cerr << "failed to start session." << std::endl;
    return -3;
  }

  while (std::cin.good()) {
    int ch = std::cin.get();
    if (!std::cin.good())
      break;
    bool eaten = client.process_key_event(weasel::key_event(ch, 0));
    std::cout << "server replies: " << eaten << std::endl;
    if (eaten) {
      WCHAR response[legacy_ipc_buffer_length];
      bool ret = client.get_response_data(
          std::bind<bool>(read_buffer, std::placeholders::_1,
                          std::placeholders::_2, std::ref(response)));
      std::cout << "get response data: " << ret << std::endl;
      std::cout << "buffer reads: " << std::endl
                << wcstomb(response) << std::endl;
    }
  }

  client.end_session();

  return 0;
}

int client_main() {
  // launch_server();
  Sleep(1000);
  weasel::ipc_client client;
  if (!client.connect()) {
    std::cerr << "failed to connect to server." << std::endl;
    return -2;
  }
  client.start_session();
  if (!client.echo()) {
    std::cerr << "failed to login." << std::endl;
    return -3;
  }
  bool eaten = client.process_key_event(weasel::key_event(L'a', 0));
  std::cout << "server replies: " << eaten << std::endl;
  if (eaten) {
    WCHAR response[legacy_ipc_buffer_length];
    bool ret = client.get_response_data(
        std::bind<bool>(read_buffer, std::placeholders::_1,
                        std::placeholders::_2, std::ref(response)));
    std::cout << "get response data: " << ret << std::endl;
    std::cout << "buffer reads: " << std::endl
              << wcstomb(response) << std::endl;
  }
  client.end_session();

  system("pause");
  return 0;
}

class TestRequestHandler : public weasel::test::mock_handler {
 public:
  std::uint32_t handle(const weasel_native_request& request) override {
    switch (request.command_id) {
      case WEASEL_IPC_ECHO:
        return request.session_id <= counter_ ? request.session_id : 0;
      case WEASEL_IPC_START_SESSION:
        return ++counter_;
      case WEASEL_IPC_PROCESS_KEY_EVENT:
        std::cerr << "ProcessKeyEvent: " << request.session_id
                  << " keycode: " << request.keycode
                  << " mask: " << request.modifiers << std::endl;
        return weasel::test::append_reply(request,
                                          L"Greeting=Hello, 小狼毫.\n");
      default:
        return 0;
    }
  }

 private:
  unsigned int counter_ = 0;
};

int server_main() {
  const HRESULT hr = ::CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED);
  if (FAILED(hr))
    return -5;
  wil::unique_couninitialize_call com;

  weasel::server_impl server;
  TestRequestHandler handler;
  server.set_request_handler(&handler);
  if (!server.start())
    return -4;
  std::cerr << "server running." << std::endl;
  int ret = weasel::test::run_mock_server(server, handler);
  std::cerr << "server quitting." << std::endl;
  return ret;
}
