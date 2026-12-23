module;
#include <windows.h>
#include "resource.h"
#include <WeaselIPC.h>
#include <WeaselUI.h>
#include <WeaselUtility.h>
#include <winsparkle.h>
#include "WeaselTrayIcon.h"
#include <WeaselConfigMenu.h>
#include <WeaselNativeLocalization.h>

module weasel.server.app;
import std;
import weasel.process;

WeaselServerApp::WeaselServerApp()
    : m_handler(std::make_unique<RimeWithWeaselHandler>(&m_ui)),
      tray_icon(m_ui) {
  // m_handler.reset(new RimeWithWeaselHandler(&m_ui));
  LOG(INFO) << "WeaselServerApp constructed";
  m_server.SetRequestHandler(m_handler.get());
  SetupMenuHandlers();
}

WeaselServerApp::~WeaselServerApp() {}

int WeaselServerApp::Run(bool check_updates) {
  LOG(INFO) << "starting IPC server window";
  if (!m_server.Start()) {
    LOG(ERROR) << "failed to start IPC server window";
    return -1;
  }
  LOG(INFO) << "IPC server window started";

  win_sparkle_set_registry_path("Software\\Rime\\Weasel\\Updates");
  // WinSparkle captures its UI locale at initialization. A Windows thread
  // locale may fall back if the selected display language is not installed.
  m_update_language = weasel::NativeUiLanguage();
  win_sparkle_set_langid(m_update_language);
  if (check_updates)
    ConfigureManualUpdateFeed();
  win_sparkle_init();
  LOG(INFO) << "creating candidate UI";
  if (!m_ui.Create(m_server.GetHWnd())) {
    LOG(ERROR) << "failed to create candidate UI";
    return -1;
  }
  LOG(INFO) << "candidate UI created";

  LOG(INFO) << "initializing Rime handler";
  m_handler->Initialize();
  LOG(INFO) << "Rime handler initialized";
  m_handler->OnUpdateUI(
      [this](bool delayed) { tray_icon.RequestRefresh(delayed); });

  LOG(INFO) << "creating tray icon";
  if (!tray_icon.Create(m_server.GetHWnd()))
    LOG(ERROR) << "failed to create tray icon";
  else
    LOG(INFO) << "tray icon created";
  m_server.SetTrayRefreshCallback([this]() { tray_icon.ApplyRefresh(); });
  tray_icon.RequestRefresh();

  if (check_updates)
    win_sparkle_check_update_with_ui();

  LOG(INFO) << "entering IPC message loop";
  int ret = m_server.Run();
  LOG(INFO) << "IPC message loop returned: " << ret;

  tray_icon.DisableRefresh();
  m_handler->Finalize();
  m_ui.Destroy();
  tray_icon.RemoveIcon();
  win_sparkle_cleanup();

  return ret;
}

void WeaselServerApp::ConfigureManualUpdateFeed() {
  // The manually selected feed may include testing versions.
  std::string feed_url = GetCustomResource("ManualUpdateFeedURL", "APPCAST");
  std::wstring channel;
  const auto ret = RegGetStringValue(
      HKEY_CURRENT_USER, L"Software\\Rime\\Weasel", L"UpdateChannel", channel);
  if (!ret && channel == L"testing")
    feed_url = GetCustomResource("TestingManualUpdateFeedURL", "APPCAST");
  if (!feed_url.empty())
    win_sparkle_set_appcast_url(feed_url.c_str());
}

bool WeaselServerApp::CheckForUpdates() {
  // The SDK cannot switch locale after init. Only an explicit update request
  // with a changed preference uses the existing /update restart path.
  if (weasel::NativeUiLanguage() != m_update_language)
    return weasel::LaunchLocalProgram(install_dir(), L"WeaselServer.exe",
                                      L"/update");
  ConfigureManualUpdateFeed();
  win_sparkle_check_update_with_ui();
  return true;
}

void WeaselServerApp::SetupMenuHandlers() {
  std::filesystem::path dir = install_dir();
  m_server.AddMenuHandler(ID_WEASELTRAY_QUIT,
                          [this] { return m_server.Stop() == 0; });
  m_server.AddMenuHandler(ID_WEASELTRAY_DEPLOY, [dir] {
    return weasel::LaunchConfigMaintenance(dir,
                                           weasel::ConfigMaintenance::Deploy);
  });
  for (const auto command : weasel::kConfigMenuCommands) {
    m_server.AddMenuHandler(command, [dir, command] {
      const auto launch = weasel::ResolveConfigMenuCommand(dir, command);
      return launch && execute(launch->executable, launch->arguments);
    });
  }
  m_server.AddMenuHandler(ID_WEASELTRAY_SYNC, [dir] {
    return weasel::LaunchConfigMaintenance(dir,
                                           weasel::ConfigMaintenance::Sync);
  });
  m_server.AddMenuHandler(ID_WEASELTRAY_WIKI,
                          std::bind(open, L"https://rime.im/docs/"));
  m_server.AddMenuHandler(ID_WEASELTRAY_HOMEPAGE,
                          std::bind(open, L"https://rime.im/"));
  m_server.AddMenuHandler(ID_WEASELTRAY_FORUM,
                          std::bind(open, L"https://rime.im/discuss/"));
  m_server.AddMenuHandler(ID_WEASELTRAY_CHECKUPDATE,
                          [this] { return CheckForUpdates(); });
  m_server.AddMenuHandler(ID_WEASELTRAY_INSTALLDIR, std::bind(explore, dir));
  m_server.AddMenuHandler(ID_WEASELTRAY_USERCONFIG,
                          std::bind(explore, WeaselUserDataPath()));
  m_server.AddMenuHandler(ID_WEASELTRAY_LOGDIR,
                          std::bind(explore, WeaselLogPath()));
}
