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

void native_engine_handler::UpdateColorTheme(BOOL darkMode) {
  if (_IsDisabled() || !m_ui)
    return;
  {
    const auto config =
        open_config(*m_state.engine, engine::config_key("weasel"));
    if (config->exists())
      _LoadBaseStyle(&*config, darkMode);
  }

  for (const auto& pair : m_session_styles)
    _RefreshSessionStyle(pair.first, false);
  const auto active = m_session_styles.find(active_session());
  m_ui->style() = render_style(
      active == m_session_styles.end() ? m_base_style : active->second);
  if (m_ui->IsShown())
    m_ui->Refresh();
}

void native_engine_handler::_RefreshSessionStyle(WeaselSessionId ipc_id,
                                                 bool created) {
  engine::session_style(
      m_state.presentation, m_state.registry, m_state.engine, ipc_id, created,
      [&](RimeSessionId session, const char* schema) {
        if (!created)
          get_session_style(ipc_id) = clone_style(m_base_style);
        if (created || schema)
          _LoadSchemaSpecificSettings(ipc_id, schema);
        _LoadAppInlinePreeditSet(ipc_id, true);
        _UpdateInlinePreeditStatus(ipc_id);
        if (created)
          _RefreshTrayIcon(session);
      });
}

void native_engine_handler::apply_base_layer(const WeaselConfig* config,
                                             WeaselStyleLayer layer,
                                             const char* name) {
  const bool base = layer == WeaselStyleLayer::Base;
  if (base)
    m_base_style = capture_style(m_ui->style());
  resolve_snapshot(engine::style_reader(config), m_base_style, base, name,
                   !base);
  m_ui->style() = render_style(m_base_style);
}

void native_engine_handler::_LoadBaseStyle(const WeaselConfig* config,
                                           bool dark) {
  engine::base_style(
      m_state.presentation, config, dark,
      [&](const WeaselConfig* layer, WeaselStyleLayer kind, const char* name) {
        apply_base_layer(layer, kind, name);
      });
}

void native_engine_handler::_LoadSchemaSpecificSettings(WeaselSessionId ipc_id,
                                                        const char* schema_id) {
  if (!m_ui)
    return;
  engine::schema_style(
      m_state.presentation, m_state.engine, schema_id,
      [&](const WeaselConfig* config, WeaselStyleLayer layer,
          const char* name) {
        if (layer == WeaselStyleLayer::Schema) {
          engine::load_notifications(m_state.policy, config, false);
          auto resolved = clone_style(m_base_style);
          resolve_snapshot(engine::style_reader(config), resolved, false, {},
                           false);
          m_ui->style() = render_style(resolved);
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

void native_engine_handler::_LoadAppInlinePreeditSet(WeaselSessionId ipc_id,
                                                     bool ignore_app_name) {
  auto& style = get_session_style(ipc_id);
  style.values.inline_preedit =
      engine::apply_inline(m_state.policy, m_state.engine,
                           to_session_id(ipc_id), ignore_app_name,
                           m_base_style.values.inline_preedit,
                           style.values.inline_preedit, m_ui != nullptr) != 0;
}

void native_engine_handler::_UpdateInlinePreeditStatus(WeaselSessionId ipc_id) {
  if (!m_ui)
    return;
  auto& session_style = get_session_style(ipc_id);
  RimeSessionId session_id = to_session_id(ipc_id);
  engine::set_inline(m_state.engine, session_id,
                     session_style.values.inline_preedit);
}
