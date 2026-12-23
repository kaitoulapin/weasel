#include "stdafx.h"
#include <RimeWithWeasel.h>
#include <weasel_engine_snapshot.h>
#include <weasel_engine_config.h>
#include <WeaselConstants.h>
#include <WeaselStyleColor.h>
#include <WeaselUtility.h>
#include <filesystem>

import weasel.text;

using namespace weasel;

void RimeWithWeaselHandler::UpdateColorTheme(BOOL darkMode) {
  if (m_disabled || !m_ui)
    return;
  auto config = engine::OpenConfig(m_engine.get(), "weasel");
  if (config) {
    if (m_ui) {
      _UpdateUIStyle(config.get(), m_ui, true);
      m_current_dark_mode = darkMode;
      if (darkMode) {
        const int BUF_SIZE = 255;
        char buffer[BUF_SIZE + 1] = {0};
        if (weasel_engine_config_string(config.get(), "style/color_scheme_dark",
                                        buffer, BUF_SIZE)) {
          std::string color_name(buffer);
          _UpdateUIStyleColor(config.get(), m_ui->style(), color_name);
        }
      }
      m_base_style = m_ui->style();
    }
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

void RimeWithWeaselHandler::_LoadSchemaSpecificSettings(
    WeaselSessionId ipc_id,
    const std::string& schema_id) {
  if (!m_ui)
    return;
  auto config = engine::OpenSchema(m_engine.get(), schema_id.c_str());
  if (!config)
    return;
  _UpdateShowNotifications(config.get());
  m_ui->style() = m_base_style;
  _UpdateUIStyle(config.get(), m_ui, false);
  auto& session_style = get_session_style(ipc_id);
  session_style = m_ui->style();
  UIStyle& style = session_style;
  // load schema color style config
  const int BUF_SIZE = 255;
  char buffer[BUF_SIZE + 1] = {0};
  const auto update_color_scheme = [&]() {
    std::string color_name(buffer);
    if (weasel_engine_config_is_map(
            config.get(), ("preset_color_schemes/" + color_name).c_str())) {
      _UpdateUIStyleColor(config.get(), style, color_name);
    } else {
      auto weaselconfig = engine::OpenConfig(m_engine.get(), "weasel");
      if (weaselconfig) {
        _UpdateUIStyleColor(weaselconfig.get(), style, color_name);
        weaselconfig.reset();
      }
    }
  };
  const char* key =
      m_current_dark_mode ? "style/color_scheme_dark" : "style/color_scheme";
  if (weasel_engine_config_string(config.get(), key, buffer, BUF_SIZE))
    update_color_scheme();
  // load schema icon start
  {
    const auto load_icon = [](const WeaselConfig* config, const char* key1,
                              const char* key2) {
      const auto user_dir = WeaselUserDataPath();
      const auto shared_dir = WeaselSharedDataPath();
      const int BUF_SIZE = 255;
      char buffer[BUF_SIZE + 1] = {0};
      if (weasel_engine_config_string(config, key1, buffer, BUF_SIZE) ||
          (key2 != NULL &&
           weasel_engine_config_string(config, key2, buffer, BUF_SIZE))) {
        auto resource = u8tow(buffer);
        if (fs::is_regular_file(user_dir / resource))
          return (user_dir / resource).wstring();
        else if (fs::is_regular_file(shared_dir / resource))
          return (shared_dir / resource).wstring();
      }
      return std::wstring();
    };
    style.current_zhung_icon =
        load_icon(config.get(), "schema/icon", "schema/zhung_icon");
    style.current_ascii_icon =
        load_icon(config.get(), "schema/ascii_icon", NULL);
    style.current_full_icon = load_icon(config.get(), "schema/full_icon", NULL);
    style.current_half_icon = load_icon(config.get(), "schema/half_icon", NULL);
  }
  // load schema icon end
  config.reset();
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

bool LoadWeaselUIStyleColors(RimeConfig* config,
                             UIStyle& style,
                             const std::string& theme);

bool RimeWithWeaselHandler::_UpdateUIStyleColor(const WeaselConfig* config,
                                                UIStyle& style,
                                                const std::string& color) {
  return LoadWeaselUIStyleColors(weasel_engine_config_raw(config), style,
                                 color);
}

void RimeWithWeaselHandler::_UpdateUIStyle(const WeaselConfig* config,
                                           UI* ui,
                                           bool initialize) {
  LoadWeaselUIStyle(weasel_engine_config_raw(config), ui->style(), initialize);
}

void RimeWithWeaselHandler::_UpdateInlinePreeditStatus(WeaselSessionId ipc_id) {
  if (!m_ui)
    return;
  auto& session_style = get_session_style(ipc_id);
  RimeSessionId session_id = to_session_id(ipc_id);
  weasel_policy_set_inline(m_engine.get(), session_id,
                           session_style.inline_preedit);
}
