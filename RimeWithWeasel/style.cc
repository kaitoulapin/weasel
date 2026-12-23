#include "stdafx.h"
#include <RimeWithWeasel.h>
#include <weasel_engine_snapshot.h>
#include <weasel_engine_config.h>
#include <WeaselConstants.h>
#include <WeaselStyleColor.h>
#include <WeaselStyleRust.h>
#include <WeaselUtility.h>
#include <filesystem>

import weasel.text;

using namespace weasel;

void RimeWithWeaselHandler::UpdateColorTheme(BOOL darkMode) {
  if (m_disabled || !m_ui)
    return;
  auto config = engine::OpenConfig(m_engine.get(), "weasel");
  if (config) {
    _LoadBaseStyle(config.get(), darkMode, false);
    config.reset();
  }

  for (auto& pair : m_session_styles) {
    engine::WithStatus(
        m_engine.get(), to_session_id(pair.first),
        [&](const WeaselStatusView& status) {
          pair.second = m_base_style;
          if (status.schema_id)
            _LoadSchemaSpecificSettings(pair.first, status.schema_id);
          _LoadAppInlinePreeditSet(pair.first, true);
          _UpdateInlinePreeditStatus(pair.first);
          weasel_sessions_record_ascii(m_sessions.get(), pair.first,
                                       status.ascii_mode);
          weasel_sessions_set_synced(m_sessions.get(), pair.first, false);
        });
  }
  const auto active = m_session_styles.find(active_session());
  m_ui->style() =
      active == m_session_styles.end() ? m_base_style : active->second;
  if (m_ui->IsShown())
    m_ui->Refresh();
}

void RimeWithWeaselHandler::_LoadBaseStyle(const WeaselConfig* config,
                                           bool dark,
                                           bool initialize_notifications) {
  engine::BaseStyle(
      m_presentation.get(), config, dark,
      [&](const WeaselConfig* layer, WeaselStyleLayer kind, const char* name) {
        if (kind == WeaselStyleLayer::Base) {
          ResolveUIStyle(engine::StyleReader(layer), m_ui->style(), true, {},
                         false);
          if (initialize_notifications)
            _UpdateShowNotifications(layer, true);
        } else {
          ResolveUIStyle(engine::StyleReader(layer), m_ui->style(), false, name,
                         true);
        }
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
          _UpdateShowNotifications(config);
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
          const auto user_dir = WeaselUserDataPath();
          const auto shared_dir = WeaselSharedDataPath();
          const auto resource = u8tow(name);
          if (fs::is_regular_file(user_dir / resource))
            path = (user_dir / resource).wstring();
          else if (fs::is_regular_file(shared_dir / resource))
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
  const int value = weasel_policy_inline(m_policy.get(), m_engine.get(),
                                         to_session_id(ipc_id), ignore_app_name,
                                         m_base_style.inline_preedit);
  if (value >= 0 && style.inline_preedit != !!value) {
    style.inline_preedit = !!value;
    _UpdateInlinePreeditStatus(ipc_id);
  }
}

void RimeWithWeaselHandler::_UpdateShowNotifications(const WeaselConfig* config,
                                                     bool initialize) {
  weasel_policy_load_notifications(m_policy.get(), config, initialize);
}

void RimeWithWeaselHandler::_UpdateInlinePreeditStatus(WeaselSessionId ipc_id) {
  if (!m_ui)
    return;
  auto& session_style = get_session_style(ipc_id);
  RimeSessionId session_id = to_session_id(ipc_id);
  weasel_policy_set_inline(m_engine.get(), session_id,
                           session_style.inline_preedit);
}
