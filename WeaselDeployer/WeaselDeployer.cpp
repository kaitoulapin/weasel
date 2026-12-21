// WeaselDeployer.cpp : Defines the entry point for the application.
//
#include "stdafx.h"
#include <WeaselUtility.h>
#include <iostream>
#include "WeaselDeployer.h"
#include "Configurator.h"
#include <ShellScalingApi.h>

CAppModule _Module;

#include <WeaselDeployerRust.h>

static int Run(WeaselDeployerAction action, const wchar_t* const* argv);

static int ShowHelp() {
  WCHAR msg[2048] = {0};
  std::wstring help;
  if (LoadString(GetModuleHandle(NULL), IDS_STR_HELP, msg, _countof(msg))) {
    help = msg;
    help += u8tow(weasel_deployer_help_text(WeaselDeployerHelp::DictionarySuffix));
  } else {
    help = u8tow(weasel_deployer_help_text(WeaselDeployerHelp::Fallback));
  }
  MessageBox(NULL, help.c_str(), L"Weasel Deployer", MB_ICONINFORMATION | MB_OK);
  return 0;
}

static void DetachGuiConsole() {
  HWND console = GetConsoleWindow();
  if (console) {
    DWORD processes[64] = {0};
    const DWORD count = GetConsoleProcessList(processes, _countof(processes));
    if (count == 1 && processes[0] == GetCurrentProcessId()) {
      ShowWindow(console, SW_HIDE);
    }
  }
  FreeConsole();
}

static void ConfigureNativeProcess() {
  LoadWeaselLogLevelFromRegistry();
  SetProcessDpiAwareness(PROCESS_PER_MONITOR_DPI_AWARE);
  LANGID langId = get_language_id();
  SetThreadUILanguage(langId);
  SetThreadLocale(langId);
}

static HRESULT InitializeAtl() {
  // Keep the existing WTL window thunk and common-control initialization.
  ::DefWindowProc(NULL, 0, 0, 0L);
  AtlInitCommonControls(ICC_BAR_CLASSES);
  return _Module.Init(NULL, GetModuleHandle(NULL));
}

#ifdef WEASEL_DEPLOYER_ATL_PROBE
// Exercise real resource templates through ATL's window thunk. The probe
// never opens a production profile or connects to the input service.
template <int DialogId>
class AtlProbeDialog : public CDialogImpl<AtlProbeDialog<DialogId>> {
 public:
  enum { IDD = DialogId };
  BEGIN_MSG_MAP(AtlProbeDialog)
  MESSAGE_HANDLER(WM_INITDIALOG, OnInitDialog)
  END_MSG_MAP()
  LRESULT OnInitDialog(UINT, WPARAM, LPARAM, BOOL&) {
    this->EndDialog(IDOK);
    return TRUE;
  }
};

extern "C" int weasel_deployer_atl_probe() noexcept {
  if (ATL::_AtlWinModule.cbSize != sizeof(ATL::_AtlWinModule)) {
    std::cerr << "ATL window module constructor did not run." << std::endl;
    return 91;
  }
  if (FAILED(InitializeAtl()))
    return 92;
  AtlProbeDialog<IDD_SWITCHER_SETTING> switcher;
  AtlProbeDialog<IDD_STYLE_SETTING> style;
  AtlProbeDialog<IDD_DICT_MANAGEMENT> dictionary;
  const bool opened = switcher.DoModal() == IDOK && style.DoModal() == IDOK &&
                      dictionary.DoModal() == IDOK;
  _Module.Term();
  if (!opened)
    return 93;
  std::cout << "ATL opened and closed all three Deployer dialog templates."
            << std::endl;
  return 0;
}
#endif

extern "C" void weasel_deployer_detach_console() noexcept {
  DetachGuiConsole();
}

extern "C" int weasel_deployer_prepare_native() noexcept {
  try {
    ConfigureNativeProcess();
    return 1;
  } catch (...) {
    return 0;
  }
}

extern "C" int weasel_deployer_init_atl() noexcept {
  try {
    return SUCCEEDED(InitializeAtl());
  } catch (...) {
    return 0;
  }
}

extern "C" void weasel_deployer_term_atl() noexcept {
  _Module.Term();
}

extern "C" int weasel_deployer_prepare_profile() noexcept {
  try {
    CreateDirectory(WeaselUserDataPath().c_str(), NULL);
    return 1;
  } catch (...) {
    return 0;
  }
}

extern "C" int weasel_deployer_run_native(
    WeaselDeployerAction action, const wchar_t* const* argv) noexcept {
  try {
    return Run(action, argv);
  } catch (...) {
    return 1;
  }
}

static int Run(WeaselDeployerAction action, const wchar_t* const* argv) {
  using Action = WeaselDeployerAction;
  if (action == Action::Help)
    return ShowHelp();

  // Rust has already validated the command and arity. This adapter only
  // invokes the selected operation and retains the native dialogs.
  Configurator configurator;
  switch (action) {
    case Action::Configure:
      configurator.Initialize();
      return configurator.Run(false);
    case Action::Deploy:
      return configurator.RunRustWorkspace(false);
    case Action::Install:
      return configurator.RunRustWorkspace(true);
    case Action::Sync:
      return configurator.RunRustSync();
    case Action::DictionaryDialog:
      configurator.Initialize();
      return configurator.DictManagement();
    case Action::DictionaryHelp:
    case Action::DictionaryUsageError:
      configurator.Initialize();
      std::wcerr << u8tow(weasel_deployer_help_text(WeaselDeployerHelp::DictionaryUsage));
      return action == Action::DictionaryHelp ? 0 : 2;
    case Action::DictionaryList:
      return configurator.RunRustDictionary(action, nullptr, nullptr);
    case Action::DictionaryBackup:
    case Action::DictionaryRestore:
      return configurator.RunRustDictionary(action, argv[2], nullptr);
    case Action::DictionaryExport:
    case Action::DictionaryImport:
      return configurator.RunRustDictionary(action, argv[2], argv[3]);
    case Action::Help:
      break;
  }
  return 1;
}
