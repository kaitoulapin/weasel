module;
#include <windows.h>
#include <WeaselIPC.h>
#include <WeaselUI.h>
#include <weasel_engine_config.h>
#include <weasel_engine_policy.h>
#include <weasel_engine_presentation.h>
#include <weasel_engine_snapshot.h>
#include <WeaselStyleRust.h>

module weasel.engine;
import std;
import weasel.text;
import weasel.system;

using namespace weasel;

void RimeWithWeaselHandler::UpdateColorTheme(BOOL darkMode) {
  if (_IsDisabled() || !m_ui)
    return;
  auto config = engine::OpenConfig(m_engine.get(), "weasel");
  if (config) {
    _LoadBaseStyle(config.get(), darkMode);
    config.reset();
  }

  for (const auto& pair : m_session_styles)
    _RefreshSessionStyle(pair.first, false);
  const auto active = m_session_styles.find(active_session());
  m_ui->style() =
      active == m_session_styles.end() ? m_base_style : active->second;
  if (m_ui->IsShown())
    m_ui->Refresh();
}

void RimeWithWeaselHandler::_RefreshSessionStyle(WeaselSessionId ipc_id,
                                                 bool created) {
  engine::SessionStyle(m_presentation.get(), m_sessions.get(), m_engine.get(),
                       ipc_id, created,
                       [&](RimeSessionId session, const char* schema) {
                         if (!created)
                           get_session_style(ipc_id) = m_base_style;
                         if (created || schema)
                           _LoadSchemaSpecificSettings(ipc_id, schema);
                         _LoadAppInlinePreeditSet(ipc_id, true);
                         _UpdateInlinePreeditStatus(ipc_id);
                         if (created)
                           _RefreshTrayIcon(session);
                       });
}

void RimeWithWeaselHandler::apply_base_layer(const WeaselConfig* config,
                                             WeaselStyleLayer layer,
                                             const char* name) {
  const bool base = layer == WeaselStyleLayer::Base;
  ResolveUIStyle(engine::StyleReader(config), m_ui->style(), base, name, !base);
}

void RimeWithWeaselHandler::_LoadBaseStyle(const WeaselConfig* config,
                                           bool dark) {
  engine::BaseStyle(
      m_presentation.get(), config, dark,
      [&](const WeaselConfig* layer, WeaselStyleLayer kind, const char* name) {
        apply_base_layer(layer, kind, name);
      });
  m_base_style = m_ui->style();
}

void RimeWithWeaselHandler::_LoadSchemaSpecificSettings(WeaselSessionId ipc_id,
                                                        const char* schema_id) {
  if (!m_ui)
    return;
  engine::SchemaStyle(
      m_presentation.get(), m_engine.get(), schema_id,
      [&](const WeaselConfig* config, WeaselStyleLayer layer,
          const char* name) {
        if (layer == WeaselStyleLayer::Schema) {
          weasel_policy_load_notifications(m_policy.get(), config, false);
          m_ui->style() = m_base_style;
          ResolveUIStyle(engine::StyleReader(config), m_ui->style(), false, {},
                         false);
          get_session_style(ipc_id) = m_ui->style();
        } else {
          ResolveUIStyle(engine::StyleReader(config), get_session_style(ipc_id),
                         false, name, true);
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
            style.current_zhung_icon = std::move(path);
            break;
          case WeaselSchemaIcon::Ascii:
            style.current_ascii_icon = std::move(path);
            break;
          case WeaselSchemaIcon::Full:
            style.current_full_icon = std::move(path);
            break;
          case WeaselSchemaIcon::Half:
            style.current_half_icon = std::move(path);
            break;
        }
      });
}

void RimeWithWeaselHandler::_LoadAppInlinePreeditSet(WeaselSessionId ipc_id,
                                                     bool ignore_app_name) {
  auto& style = get_session_style(ipc_id);
  style.inline_preedit =
      weasel_policy_apply_inline(m_policy.get(), m_engine.get(),
                                 to_session_id(ipc_id), ignore_app_name,
                                 m_base_style.inline_preedit,
                                 style.inline_preedit, m_ui != nullptr) != 0;
}

void RimeWithWeaselHandler::_UpdateInlinePreeditStatus(WeaselSessionId ipc_id) {
  if (!m_ui)
    return;
  auto& session_style = get_session_style(ipc_id);
  RimeSessionId session_id = to_session_id(ipc_id);
  weasel_policy_set_inline(m_engine.get(), session_id,
                           session_style.inline_preedit);
}
