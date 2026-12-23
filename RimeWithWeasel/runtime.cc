module;
#include <windows.h>
#include <WeaselIPC.h>
#include <WeaselUI.h>
#include <weasel_engine_dispatch.h>
#include <weasel_engine_runtime.h>
#include <weasel_engine_service.h>
#include <WeaselConstants.h>
#include <wil/resource.h>

module weasel.engine;
import std;
import weasel.text;
import weasel.log;
import weasel.system;
import weasel.localization;

using namespace weasel;

RimeWithWeaselHandler::RimeWithWeaselHandler(UI* ui)
    : m_ui(ui), _UpdateUICallback(NULL) {
  // Resolve static deploy notifications once, never while processing keys.
  const auto language = native_ui_language();
  m_deploy_start = native_text(language, native_message::deploy_start);
  m_deploy_success = native_text(language, native_message::deploy_success);
  m_deploy_failure = native_text(language, native_message::deploy_failure);
  weasel::log(weasel::log_level::info) << "constructing RimeWithWeaselHandler";
  m_ui->InServer() = true;
  weasel::log(weasel::log_level::info) << "setting up Rime traits";
  _Setup();
  weasel::log(weasel::log_level::info) << "RimeWithWeaselHandler constructed";
}

RimeWithWeaselHandler::~RimeWithWeaselHandler() {
  weasel_service_stop(m_engine.get(), m_sessions.get());
}

void RimeWithWeaselHandler::_RefreshTrayIcon(RimeSessionId session_id) {
  if (!_UpdateUICallback)
    return;
  // Rust decides whether the native tray refresh needs the Explorer delay.
  _UpdateUICallback(weasel_tray_refresh_delayed(m_engine.get(), session_id));
}

void RimeWithWeaselHandler::_Setup() {
  const auto shared_dir = wtou8(weasel::shared_data_path().wstring());
  const auto user_dir = wtou8(weasel::user_data_path().wstring());
  const auto distribution_name = wtou8(weasel::ime_display_name());
  const auto log_dir = wtou8(weasel::log_path().wstring());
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
      probe && !blocked && m_ui && weasel::is_user_dark_mode()};
  if (probe && !blocked)
    weasel::log(weasel::log_level::info)
        << "Starting Rime runtime and checking maintenance";
  const auto result = engine::StartService(
      m_engine.get(), m_sessions.get(), m_policy.get(), m_presentation.get(),
      options, m_service_state,
      [&](const WeaselConfig* config, WeaselStyleLayer layer,
          const char* name) { _ApplyBaseLayer(config, layer, name); });
  if (result.state == WeaselServiceState::Failed)
    weasel::log(weasel::log_level::error) << "Cannot start the Rime runtime";
  else if (result.state == WeaselServiceState::MaintenanceFinished)
    weasel::log(weasel::log_level::info) << "Rime maintenance finished";
  if (result.style_loaded) {
    m_base_style = m_ui->style();
    // Warm up native resources with the final style.
    m_ui->Refresh();
    m_ui->Hide();
  }
  return result.attempted != 0;
}

void RimeWithWeaselHandler::Finalize() {
  weasel::log(weasel::log_level::info) << "Finalizing la rime.";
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
