module;
#include <windows.h>
#include <WeaselIPC.h>
#include <WeaselUI.h>
#include <weasel_engine_dispatch.h>
#include <weasel_engine_runtime.h>
#include <weasel_engine_service.h>
#include <WeaselConstants.h>
#include <weasel_style_bridge.h>
#include <wil/resource.h>

module weasel.engine.native;
import std;
import weasel.style.snapshot;
import weasel.text;
import weasel.log;
import weasel.system;
import weasel.localization;

using namespace weasel;

native_engine_handler::native_engine_handler(Server& server, UI* ui)
    : m_ui(ui), _UpdateUICallback(NULL) {
  // Resolve static deploy notifications once, never while processing keys.
  const auto language = native_ui_language();
  m_deploy_start = native_text(language, native_message::deploy_start);
  m_deploy_success = native_text(language, native_message::deploy_success);
  m_deploy_failure = native_text(language, native_message::deploy_failure);
  weasel::log(weasel::log_level::info) << "constructing native_engine_handler";
  m_ui->InServer() = true;
  weasel::log(weasel::log_level::info) << "setting up Rime traits";
  _Setup(server);
  weasel::log(weasel::log_level::info) << "native_engine_handler constructed";
}

native_engine_handler::~native_engine_handler() = default;

void native_engine_handler::_RefreshTrayIcon(RimeSessionId session_id) {
  if (!_UpdateUICallback)
    return;
  // Rust decides whether the native tray refresh needs the Explorer delay.
  _UpdateUICallback(weasel_tray_refresh_delayed(m_state.engine, session_id));
}

void native_engine_handler::_Setup(Server& server) {
  const auto shared_dir = wtou8(weasel::shared_data_path().wstring());
  const auto user_dir = wtou8(weasel::user_data_path().wstring());
  const auto distribution_name = wtou8(weasel::ime_display_name());
  const auto log_dir = wtou8(weasel::log_path().wstring());
  const WeaselRuntimeTraits traits{
      shared_dir.c_str(), user_dir.c_str(),
      shared_dir.c_str(), distribution_name.c_str(),
      WEASEL_CODE_NAME,   WEASEL_VERSION,
      "rime.weasel",      log_dir.c_str()};
  m_state = server.prepare_engine(traits);
  if (!m_state.engine)
    throw std::runtime_error("Cannot prepare librime runtime");
}

weasel_service_environment native_engine_handler::service_environment() {
  const bool blocked = _IsDeployerRunning();
  return {blocked, m_ui != nullptr,
          !blocked && m_ui && weasel::is_user_dark_mode()};
}

void native_engine_handler::Initialize() {
  // Initial startup precedes the listener. IPC maintenance uses the same
  // Rust service API directly, with the pure Windows environment effects.
  const auto environment = service_environment();
  const WeaselServiceOptions options{environment.deployer_running, false,
                                     environment.render, environment.dark};
  auto state = WeaselServiceState::Stopped;
  const auto result = engine::StartService(
      m_state.engine, m_state.registry, m_state.policy, m_state.presentation,
      options, state,
      [&](const WeaselConfig* config, WeaselStyleLayer layer,
          const char* name) { apply_base_layer(config, layer, name); });
  if (result.state == WeaselServiceState::Failed)
    weasel::log(weasel::log_level::error) << "Cannot start the Rime runtime";
  else if (result.state == WeaselServiceState::MaintenanceFinished)
    weasel::log(weasel::log_level::info) << "Rime maintenance finished";
  if (result.style_loaded)
    warmup_base_style();
}

void native_engine_handler::warmup_base_style() {
  m_base_style = style_data::capture_style(m_ui->style());
  m_ui->Refresh();
  m_ui->Hide();
}

void native_engine_handler::Finalize() {
  weasel::log(weasel::log_level::info) << "Finalizing la rime.";
  weasel_service_stop(m_state.engine, m_state.registry);
  clear_session_styles();
}

void native_engine_handler::OnUpdateUI(std::function<void(bool)> const& cb) {
  _UpdateUICallback = cb;
}

bool native_engine_handler::_IsDeployerRunning() {
  HANDLE handle = CreateMutexW(nullptr, TRUE, L"WeaselDeployerMutex");
  const DWORD error = GetLastError();
  wil::unique_handle mutex{handle};
  return mutex && error == ERROR_ALREADY_EXISTS;
}
