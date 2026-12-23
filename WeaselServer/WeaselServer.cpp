// WeaselServer.cpp : main source file for WeaselServer.exe
//

#include <windows.h>
#include <tchar.h>
#include "resource.h"
#include <weasel_server_startup.h>
#include <imm.h>
#include <ShellScalingApi.h>
#include <WinUser.h>
#include <commctrl.h>
#include <wil/resource.h>

import std;
import weasel.server.app;
import weasel.log;
import weasel.system;
import weasel.localization;
#pragma comment(lib, "Shcore.lib")

int WINAPI _tWinMain(HINSTANCE /*hInstance*/,
                     HINSTANCE /*hPrevInstance*/,
                     LPTSTR lpstrCmdLine,
                     int nCmdShow) {
  weasel::load_log_level();
  LANGID langId = weasel::native_ui_language();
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

  const auto next = weasel_server_startup(
      lpstrCmdLine, std::wstring_view(lpstrCmdLine).size(),
      ID_WEASELTRAY_ENABLE_ASCII, ID_WEASELTRAY_DISABLE_ASCII);
  switch (next) {
    case weasel_startup_next::exit:
      return 0;
    case weasel_startup_next::open_user_directory:
      CreateDirectory(weasel::user_data_path().c_str(), nullptr);
      WeaselServerApp::explore(weasel::user_data_path());
      return 0;
    case weasel_startup_next::open_install_directory:
      WeaselServerApp::explore(WeaselServerApp::install_dir());
      return 0;
    case weasel_startup_next::failed:
      weasel::log(weasel::log_level::error) << "Server startup failed";
      return -1;
    case weasel_startup_next::run:
    case weasel_startup_next::run_with_update:
      break;
  }
  const bool check_updates = next == weasel_startup_next::run_with_update;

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
