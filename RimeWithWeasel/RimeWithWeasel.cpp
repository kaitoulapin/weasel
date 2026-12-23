#include "stdafx.h"
#include <RimeWithWeasel.h>
#include <weasel_engine_config.h>
#include <WeaselConstants.h>
#include <WeaselStyleColor.h>
#include <WeaselUtility.h>
#include <WeaselNativeLocalization.h>
#include <stdexcept>
#include <wil/resource.h>

import weasel.text;

using namespace weasel;

RimeWithWeaselHandler::RimeWithWeaselHandler(UI* ui)
    : m_ui(ui), _UpdateUICallback(NULL) {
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
  weasel_service_stop(m_engine.get(), m_sessions.get());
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
  _InitializeService(false);
}

bool RimeWithWeaselHandler::_InitializeService(bool resume_only) {
  // An ordinary resume of an already-enabled service does not probe the
  // deployer lock or read UI settings. Rust decides whether startup is needed.
  const bool probe = !resume_only || _IsDisabled();
  const bool blocked = probe && _IsDeployerRunning();
  const WeaselServiceOptions options{
      blocked, resume_only, m_ui != nullptr,
      probe && !blocked && m_ui && IsUserDarkMode()};
  if (probe && !blocked)
    LOG(INFO) << "Starting Rime runtime and checking maintenance";
  const auto result = engine::StartService(
      m_engine.get(), m_sessions.get(), m_policy.get(), m_presentation.get(),
      options, m_service_state,
      [&](const WeaselConfig* config, WeaselStyleLayer layer,
          const char* name) { _ApplyBaseLayer(config, layer, name); });
  if (result.state == WeaselServiceState::Failed)
    LOG(ERROR) << "Cannot start the Rime runtime";
  else if (result.state == WeaselServiceState::MaintenanceFinished)
    LOG(INFO) << "Rime maintenance finished";
  if (result.style_loaded) {
    m_base_style = m_ui->style();
    // Warm up native resources with the final style.
    m_ui->Refresh();
    m_ui->Hide();
  }
  return result.attempted != 0;
}

void RimeWithWeaselHandler::Finalize() {
  LOG(INFO) << "Finalizing la rime.";
  m_service_state = weasel_service_stop(m_engine.get(), m_sessions.get());
  m_session_styles.clear();
}

void RimeWithWeaselHandler::StartMaintenance() {
  Finalize();
  _UpdateUI(0);
}

void RimeWithWeaselHandler::EndMaintenance() {
  if (_InitializeService(true))
    _UpdateUI(0);
  // Preserve the original invalidation after the native status update.
  clear_sessions();
}

void RimeWithWeaselHandler::OnUpdateUI(std::function<void(bool)> const& cb) {
  _UpdateUICallback = cb;
}

bool RimeWithWeaselHandler::_IsDeployerRunning() {
  HANDLE handle = CreateMutexW(nullptr, TRUE, L"WeaselDeployerMutex");
  const DWORD error = GetLastError();
  wil::unique_handle mutex{handle};
  return mutex && error == ERROR_ALREADY_EXISTS;
}
