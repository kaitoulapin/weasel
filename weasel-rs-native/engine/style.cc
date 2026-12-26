module;
#include <weasel_engine_abi.h>
#include <windows.h>
#include <WeaselIPC.h>
#include <WeaselUI.h>
#include <WeaselStyleRust.h>
#include <weasel_style_bridge.h>

module weasel.engine.native;
import std;
import weasel.engine.adapter;
import weasel.style.snapshot;
import weasel.text;
import weasel.system;
import weasel.system_theme;

using namespace weasel;
using namespace weasel::style_data;

void native_engine_handler::UpdateColorTheme(BOOL dark_mode) {
  if (is_disabled() || !ui_)
    return;
  {
    const auto config = open_frontend_config(*state_.engine);
    if (config->exists())
      load_base_style(&*config, dark_mode);
  }

  for (auto id : session_styles_->style_ids())
    refresh_session_style(id, false);
  ui_->style() =
      render_style(session_styles_->active_snapshot(active_session()));
  ui_->style().independent_render_mode = independent_render_mode_;
  if (ui_->IsShown())
    ui_->Refresh();
}

void native_engine_handler::refresh_session_style(ipc_session_id ipc_id,
                                                  bool created) {
  auto intermediate = default_style();
  bool applied = false;
  const auto palette = weasel::system_theme::snapshot();
  if (session_styles_->refresh_client_style(
          *state_.presentation, *state_.policy, *state_.engine,
          *state_.registry, ipc_id, created, {palette.data(), palette.size()},
          intermediate, applied)) {
    if (applied) {
      ui_->style() = render_style(intermediate);
      ui_->style().independent_render_mode = independent_render_mode_;
    }
    if (created)
      refresh_tray_icon(to_session_id(ipc_id));
  }
}

void native_engine_handler::apply_base_layer(const WeaselConfig* config,
                                             WeaselStyleLayer layer,
                                             const char* name) {
  const bool base = layer == WeaselStyleLayer::Base;
  if (base) {
    apply_render_preferences(config);
    session_styles_->capture_base(capture_style(ui_->style()));
  }
  const auto palette = weasel::system_theme::snapshot();
  session_styles_->base_layer_config(*config, static_cast<int>(layer),
                                     engine::config_key(name),
                                     {palette.data(), palette.size()});
  ui_->style() = render_style(session_styles_->base_snapshot());
  ui_->style().independent_render_mode = independent_render_mode_;
}

void native_engine_handler::apply_render_preferences(
    const WeaselConfig* config) {
  independent_render_mode_ = config->independent_render_mode();
  renderer_priority_ = config->renderer_priority();
  const auto gpu_backend = config->vello_gpu_backend();
  ui_->set_vello_requested(
      config->vello_requested(),
      std::string_view(gpu_backend.data(), gpu_backend.size()));
  if (renderer_preferences_callback_)
    renderer_preferences_callback_(independent_render_mode_,
                                   renderer_priority_);
}

bool native_engine_handler::reload_render_preferences(DWORD expected) {
  if (is_disabled() || !ui_)
    return false;
  const auto config = open_frontend_config(*state_.engine);
  if (!config->exists())
    return false;
  const DWORD actual = static_cast<DWORD>(config->independent_render_mode()) |
                       (static_cast<DWORD>(config->renderer_priority()) << 8);
  // Reject a stale cached frontend rather than acknowledging an unapplied
  // change. Settings can then report the need to restart Weasel.
  if (actual != expected)
    return false;
  apply_render_preferences(&*config);
  ui_->style().independent_render_mode = independent_render_mode_;
  // Do not refresh session styles, destroy sessions, or touch Rime policy.
  // Subsequent responses carry the new rendering mode even for live sessions.
  return true;
}

void native_engine_handler::load_base_style(const WeaselConfig* config,
                                            bool dark) {
  engine::base_style(
      state_.presentation, config, dark,
      [&](const WeaselConfig* layer, WeaselStyleLayer kind, const char* name) {
        apply_base_layer(layer, kind, name);
      });
}

void native_engine_handler::load_schema_specific_settings(
    ipc_session_id ipc_id,
    const char* schema_id) {
  if (!ui_)
    return;
  auto intermediate = default_style();
  const auto palette = weasel::system_theme::snapshot();
  if (session_styles_->schema_client_style(
          *state_.presentation, *state_.policy, *state_.engine, ipc_id,
          engine::config_key(schema_id ? schema_id : ""),
          {palette.data(), palette.size()}, intermediate)) {
    ui_->style() = render_style(intermediate);
    ui_->style().independent_render_mode = independent_render_mode_;
  }
}

void native_engine_handler::load_app_inline_preedit(ipc_session_id ipc_id,
                                                    bool ignore_app_name) {
  session_styles_->inline_client_style(*state_.policy, *state_.engine,
                                       to_session_id(ipc_id), ipc_id,
                                       ignore_app_name);
}

void native_engine_handler::update_inline_preedit_status(
    ipc_session_id ipc_id) {
  if (!ui_)
    return;
  const auto session_style = get_session_style(ipc_id);
  RimeSessionId session_id = to_session_id(ipc_id);
  engine::set_inline(state_.engine, session_id,
                     session_style.values.inline_preedit);
}
