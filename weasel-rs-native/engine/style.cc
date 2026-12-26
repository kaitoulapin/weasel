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

  for (const auto& pair : session_styles_)
    refresh_session_style(pair.first, false);
  const auto active = session_styles_.find(active_session());
  ui_->style() = render_style(active == session_styles_.end() ? base_style_
                                                              : active->second);
  ui_->style().independent_render_mode = independent_render_mode_;
  if (ui_->IsShown())
    ui_->Refresh();
}

void native_engine_handler::refresh_session_style(ipc_session_id ipc_id,
                                                  bool created) {
  engine::session_style(
      state_.presentation, state_.registry, state_.engine, ipc_id, created,
      [&](RimeSessionId session, const char* schema) {
        if (!created)
          get_session_style(ipc_id) = clone_style(base_style_);
        if (created || schema)
          load_schema_specific_settings(ipc_id, schema);
        load_app_inline_preedit(ipc_id, true);
        update_inline_preedit_status(ipc_id);
        if (created)
          refresh_tray_icon(session);
      });
}

void native_engine_handler::apply_base_layer(const WeaselConfig* config,
                                             WeaselStyleLayer layer,
                                             const char* name) {
  const bool base = layer == WeaselStyleLayer::Base;
  if (base) {
    apply_render_preferences(config);
    base_style_ = capture_style(ui_->style());
  }
  resolve_snapshot(engine::style_reader(config), base_style_, base, name,
                   !base);
  ui_->style() = render_style(base_style_);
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
  engine::schema_style(
      state_.presentation, state_.engine, schema_id,
      [&](const WeaselConfig* config, WeaselStyleLayer layer,
          const char* name) {
        if (layer == WeaselStyleLayer::Schema) {
          engine::load_notifications(state_.policy, config, false);
          auto resolved = clone_style(base_style_);
          resolve_snapshot(engine::style_reader(config), resolved, false, {},
                           false);
          ui_->style() = render_style(resolved);
          ui_->style().independent_render_mode = independent_render_mode_;
          get_session_style(ipc_id) = std::move(resolved);
        } else {
          resolve_snapshot(engine::style_reader(config),
                           get_session_style(ipc_id), false, name, true);
        }
      },
      [&](WeaselSchemaIcon kind, const char* name) {
        // Keep Windows data paths and native wide path semantics here.
        std::wstring path;
        if (name) {
          const auto user_dir = weasel::user_data_path();
          const auto shared_dir = weasel::shared_data_path();
          const auto resource = u8tow(name);
          if (std::filesystem::is_regular_file(user_dir / resource))
            path = (user_dir / resource).wstring();
          else if (std::filesystem::is_regular_file(shared_dir / resource))
            path = (shared_dir / resource).wstring();
        }
        auto& style = get_session_style(ipc_id);
        switch (kind) {
          case WeaselSchemaIcon::Native:
            style.current_zhung_icon = utf16_text(path);
            break;
          case WeaselSchemaIcon::Ascii:
            style.current_ascii_icon = utf16_text(path);
            break;
          case WeaselSchemaIcon::Full:
            style.current_full_icon = utf16_text(path);
            break;
          case WeaselSchemaIcon::Half:
            style.current_half_icon = utf16_text(path);
            break;
        }
      });
}

void native_engine_handler::load_app_inline_preedit(ipc_session_id ipc_id,
                                                    bool ignore_app_name) {
  auto& style = get_session_style(ipc_id);
  style.values.inline_preedit =
      engine::apply_inline(state_.policy, state_.engine, to_session_id(ipc_id),
                           ignore_app_name, base_style_.values.inline_preedit,
                           style.values.inline_preedit, ui_ != nullptr) != 0;
}

void native_engine_handler::update_inline_preedit_status(
    ipc_session_id ipc_id) {
  if (!ui_)
    return;
  auto& session_style = get_session_style(ipc_id);
  RimeSessionId session_id = to_session_id(ipc_id);
  engine::set_inline(state_.engine, session_id,
                     session_style.values.inline_preedit);
}
