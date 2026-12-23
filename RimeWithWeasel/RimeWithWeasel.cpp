#include "stdafx.h"
#include <RimeWithWeasel.h>
#include <weasel_engine_config.h>
#include <WeaselConstants.h>
#include <WeaselStyleColor.h>
#include <WeaselUtility.h>
#include <WeaselNativeLocalization.h>
#include <stdexcept>

import weasel.text;

using namespace weasel;

RimeWithWeaselHandler::RimeWithWeaselHandler(UI* ui)
    : m_ui(ui),
      m_disabled(true),
      m_current_dark_mode(false),
      m_show_notifications_time(1200),
      _UpdateUICallback(NULL) {
  // Resolve static deploy notifications once, never while processing keys.
  const auto language = NativeUiLanguage();
  m_deploy_start = NativeText(language, NativeMessage::DeployStart);
  m_deploy_success = NativeText(language, NativeMessage::DeploySuccess);
  m_deploy_failure = NativeText(language, NativeMessage::DeployFailure);
  LOG(INFO) << "constructing RimeWithWeaselHandler";
  m_ui->InServer() = true;
  LOG(INFO) << "setting up Rime traits";
  _Setup();
  LOG(INFO) << "RimeWithWeaselHandler constructed";
}

RimeWithWeaselHandler::~RimeWithWeaselHandler() {
  m_show_notifications.clear();
  clear_sessions();
  m_app_options.clear();
}

void RimeWithWeaselHandler::_RefreshTrayIcon(RimeSessionId session_id) {
  if (!_UpdateUICallback)
    return;
  char app_name[256] = {};
  const bool found = weasel_engine_get_property(
      m_engine.get(), session_id, "client_app", app_name, sizeof(app_name) - 1);
  // Preserve the Explorer delay without creating an unmanaged worker thread.
  _UpdateUICallback(!found || u8tow(app_name) == L"explorer.exe");
}

void RimeWithWeaselHandler::_Setup() {
  const auto shared_dir = wtou8(WeaselSharedDataPath().wstring());
  const auto user_dir = wtou8(WeaselUserDataPath().wstring());
  const auto distribution_name = wtou8(get_weasel_ime_name());
  const auto log_dir = wtou8(WeaselLogPath().wstring());
  const WeaselRuntimeTraits traits{
      shared_dir.c_str(), user_dir.c_str(),
      shared_dir.c_str(), distribution_name.c_str(),
      WEASEL_CODE_NAME,   WEASEL_VERSION,
      "rime.weasel",      log_dir.c_str()};
  m_engine.reset(weasel_engine_prepare(&traits));
  if (!m_engine)
    throw std::runtime_error("Cannot prepare librime runtime");
}

void RimeWithWeaselHandler::Initialize() {
  m_disabled = _IsDeployerRunning();
  if (m_disabled) {
    return;
  }

  LOG(INFO) << "Initializing la rime.";
  LOG(INFO) << "starting Rime runtime and checking maintenance";
  const auto maintenance = weasel_engine_start(m_engine.get());
  if (maintenance < 0) {
    m_disabled = true;
    LOG(ERROR) << "Cannot start the Rime runtime";
    return;
  }
  if (maintenance > 0) {
    m_disabled = true;
    LOG(INFO) << "Rime maintenance finished";
  }

  auto config = engine::OpenConfig(m_engine.get(), "weasel");
  if (config) {
    if (m_ui) {
      _UpdateUIStyle(config.get(), m_ui, true);
      _UpdateShowNotifications(config.get(), true);
      m_current_dark_mode = IsUserDarkMode();
      if (m_current_dark_mode) {
        const int BUF_SIZE = 255;
        char buffer[BUF_SIZE + 1] = {0};
        if (weasel_engine_config_string(config.get(), "style/color_scheme_dark",
                                        buffer, BUF_SIZE)) {
          std::string color_name(buffer);
          _UpdateUIStyleColor(config.get(), m_ui->style(), color_name);
        }
      }
      m_base_style = m_ui->style();
      // Warm up UI resources with finalized style to avoid first-show latency.
      m_ui->Refresh();
      m_ui->Hide();
    }
    Bool global_ascii = false;
    if (weasel_engine_config_bool(config.get(), "global_ascii", &global_ascii))
      weasel_sessions_set_global_ascii(m_sessions.get(), global_ascii);
    if (!weasel_engine_config_int(config.get(), "show_notifications_time",
                                  &m_show_notifications_time))
      m_show_notifications_time = 1200;
    _LoadAppOptions(config.get(), m_app_options);
    config.reset();
  }
  m_last_schema_id.clear();
}

void RimeWithWeaselHandler::Finalize() {
  m_disabled = true;
  clear_sessions();
  LOG(INFO) << "Finalizing la rime.";
  weasel_engine_stop(m_engine.get());
}

void RimeWithWeaselHandler::StartMaintenance() {
  clear_sessions();
  Finalize();
  _UpdateUI(0);
}

void RimeWithWeaselHandler::EndMaintenance() {
  if (m_disabled) {
    Initialize();
    _UpdateUI(0);
  }
  clear_sessions();
}

void RimeWithWeaselHandler::OnUpdateUI(std::function<void(bool)> const& cb) {
  _UpdateUICallback = cb;
}

bool RimeWithWeaselHandler::_IsDeployerRunning() {
  HANDLE hMutex = CreateMutex(NULL, TRUE, L"WeaselDeployerMutex");
  bool deployer_detected = hMutex && GetLastError() == ERROR_ALREADY_EXISTS;
  if (hMutex) {
    CloseHandle(hMutex);
  }
  return deployer_detected;
}
