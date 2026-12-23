// WeaselServer.cpp : main source file for WeaselServer.exe
//

#include <windows.h>
#include <tchar.h>
#include "resource.h"
#include <WeaselIPC.h>
#include <WeaselUI.h>
#include <winsparkle.h>
#include <ShellScalingApi.h>
#include <WinUser.h>
#include <commctrl.h>
#include <wil/resource.h>
#include <WeaselNativeLocalization.h>

import std;
import weasel.server.app;
import weasel.log;
import weasel.system;
#pragma comment(lib, "Shcore.lib")

int WINAPI _tWinMain(HINSTANCE /*hInstance*/,
                     HINSTANCE /*hPrevInstance*/,
                     LPTSTR lpstrCmdLine,
                     int nCmdShow) {
  weasel::load_log_level();
  LANGID langId = weasel::NativeUiLanguage();
  SetThreadUILanguage(langId);
  SetThreadLocale(langId);

  SetProcessDpiAwareness(PROCESS_PER_MONITOR_DPI_AWARE);

  // 防止服务进程开启输入法
  ImmDisableIME(-1);

  WCHAR user_name[20] = {0};
  DWORD size = _countof(user_name);
  GetUserName(user_name, &size);
  if (!_wcsicmp(user_name, L"SYSTEM")) {
    return 1;
  }

  const HRESULT hr = ::CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED);
  if (FAILED(hr)) {
    weasel::log(weasel::log_level::error)
        << "COM initialization failed: " << hr;
    return -1;
  }
  wil::unique_couninitialize_call com;

  INITCOMMONCONTROLSEX controls{sizeof(controls), ICC_BAR_CLASSES};
  if (!::InitCommonControlsEx(&controls))
    weasel::log(weasel::log_level::warning)
        << "Common controls initialization failed";

  if (!wcscmp(L"/userdir", lpstrCmdLine)) {
    CreateDirectory(weasel::user_data_path().c_str(), NULL);
    WeaselServerApp::explore(weasel::user_data_path());
    return 0;
  }
  if (!wcscmp(L"/weaseldir", lpstrCmdLine)) {
    WeaselServerApp::explore(WeaselServerApp::install_dir());
    return 0;
  }
  if (!wcscmp(L"/ascii", lpstrCmdLine) || !wcscmp(L"/nascii", lpstrCmdLine)) {
    weasel::Client client;
    bool ascii = !wcscmp(L"/ascii", lpstrCmdLine);
    if (client.Connect())  // try to connect to running server
    {
      if (ascii)
        client.TrayCommand(ID_WEASELTRAY_ENABLE_ASCII);
      else
        client.TrayCommand(ID_WEASELTRAY_DISABLE_ASCII);
    }
    return 0;
  }

  // command line option /q stops the running server
  bool quit = !wcscmp(L"/q", lpstrCmdLine) || !wcscmp(L"/quit", lpstrCmdLine);
  // restart if already running
  {
    weasel::Client client;
    if (client.Connect())  // try to connect to running server
    {
      client.ShutdownServer();
      if (quit)
        return 0;
      int retry = 0;
      while (client.Connect() && retry < 10) {
        client.ShutdownServer();
        retry++;
        Sleep(50);
      }
      if (retry >= 10)
        return 0;
    } else if (quit)
      return 0;
  }

  bool check_updates = !wcscmp(L"/update", lpstrCmdLine);

  CreateDirectory(weasel::user_data_path().c_str(), NULL);

  int nRet = 0;
  try {
    weasel::log(weasel::log_level::info) << "constructing WeaselServerApp";
    WeaselServerApp app;
    RegisterApplicationRestart(NULL, 0);
    weasel::log(weasel::log_level::info) << "starting WeaselServerApp";
    nRet = app.Run(check_updates);
    weasel::log(weasel::log_level::info)
        << "WeaselServerApp::Run returned: " << nRet;
  } catch (DWORD error) {
    weasel::log(weasel::log_level::error)
        << "WeaselServer failed with Win32 error: " << error;
    nRet = -1;
  } catch (const std::exception& ex) {
    weasel::log(weasel::log_level::error)
        << "WeaselServer failed with exception: " << ex.what();
    nRet = -1;
  } catch (...) {
    weasel::log(weasel::log_level::error)
        << "WeaselServer failed with unknown exception";
    nRet = -1;
  }

  return nRet;
}
