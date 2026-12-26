module;
#include <weasel_engine_abi.h>
#include <windows.h>
#include <WeaselIPC.h>
#include <WeaselUI.h>
#include <WeaselConstants.h>
#include <weasel_style_bridge.h>
#include <wil/resource.h>

module weasel.engine.native;
import std;
import weasel.engine.adapter;
import weasel.style.snapshot;
import weasel.text;
import weasel.log;
import weasel.system;
import weasel.localization;

using namespace weasel;

native_engine_handler::native_engine_handler(Server& server, UI* ui) : ui_(ui) {
  // Resolve static deploy notifications once, never while processing keys.
  const auto language = native_ui_language();
  deploy_start_ = native_text(language, native_message::deploy_start);
  deploy_success_ = native_text(language, native_message::deploy_success);
  deploy_failure_ = native_text(language, native_message::deploy_failure);
  weasel::log(weasel::log_level::info) << "constructing native_engine_handler";
  ui_->InServer() = true;
  weasel::log(weasel::log_level::info) << "setting up Rime traits";
  setup(server);
  weasel::log(weasel::log_level::info) << "native_engine_handler constructed";
}

native_engine_handler::~native_engine_handler() = default;

void native_engine_handler::refresh_tray_icon(RimeSessionId session_id) {
  if (!update_ui_callback_)
    return;
  // Rust decides whether the native tray refresh needs the Explorer delay.
  update_ui_callback_(engine::refresh_tray_delayed(state_.engine, session_id));
}

void native_engine_handler::setup(Server& server) {
  const auto shared_dir = wtou8(weasel::shared_data_path().wstring());
  const auto user_dir = wtou8(weasel::user_data_path().wstring());
  const auto distribution_name = wtou8(weasel::ime_display_name());
  const auto log_dir = wtou8(weasel::log_path().wstring());
  const WeaselRuntimeTraits traits{
      shared_dir.c_str(), user_dir.c_str(),
      shared_dir.c_str(), distribution_name.c_str(),
      WEASEL_CODE_NAME,   WEASEL_VERSION,
      "rime.weasel",      log_dir.c_str()};
  state_ = server.prepare_engine(traits);
  if (!state_.engine)
    throw std::runtime_error("Cannot prepare librime runtime");
}

weasel_service_environment native_engine_handler::service_environment() {
  const bool blocked = is_deployer_running();
  return {blocked, ui_ != nullptr,
          !blocked && ui_ && weasel::is_user_dark_mode()};
}

void native_engine_handler::Initialize() {
  // Initial startup precedes the listener. IPC maintenance uses the same
  // Rust service API directly, with the pure Windows environment effects.
  const auto environment = service_environment();
  const WeaselServiceOptions options{environment.deployer_running, false,
                                     environment.render, environment.dark};
  auto state = WeaselServiceState::Stopped;
  const auto result = engine::start_service(
      state_.engine, state_.registry, state_.policy, state_.presentation,
      options, state,
      [&](const WeaselConfig* config, WeaselStyleLayer layer,
          const char* name) { apply_base_layer(config, layer, name); });
  if (result.state == WeaselServiceState::Failed)
    weasel::log(weasel::log_level::error) << "Cannot start the Rime runtime";
  else if (result.maintenance_completed)
    weasel::log(weasel::log_level::info) << "Rime maintenance finished";
  if (ui_)
    ui_->status().disabled = is_disabled();
  if (result.style_loaded)
    warmup_base_style();
}

void native_engine_handler::warmup_base_style() {
  session_styles_->capture_base(style_data::capture_style(ui_->style()));
  ui_->Refresh();
  ui_->Hide();
}

void native_engine_handler::Finalize() {
  weasel::log(weasel::log_level::info) << "Finalizing la rime.";
  engine::service_stop(state_.engine, state_.registry);
  clear_session_styles();
}

void native_engine_handler::set_update_callback(
    std::function<void(bool)> const& cb) {
  update_ui_callback_ = cb;
}

bool native_engine_handler::is_deployer_running() {
  HANDLE handle = CreateMutexW(nullptr, TRUE, L"WeaselDeployerMutex");
  const DWORD error = GetLastError();
  wil::unique_handle mutex{handle};
  return mutex && error == ERROR_ALREADY_EXISTS;
}
