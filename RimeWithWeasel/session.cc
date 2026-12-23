#include "stdafx.h"
#include <spanstream>
#include <RimeWithWeasel.h>
#include <weasel_engine_snapshot.h>
#include <WeaselConstants.h>
#include <WeaselUtility.h>

import weasel.text;

using namespace weasel;

DWORD RimeWithWeaselHandler::FindSession(WeaselSessionId ipc_id) {
  if (m_disabled)
    return 0;
  const auto session_id = to_session_id(ipc_id);
  Bool found = session_id && weasel_engine_find(m_engine.get(), session_id);
  DLOG(INFO) << "Find session: session_id = " << session_id
             << ", found = " << found;
  return found ? (ipc_id) : 0;
}

DWORD RimeWithWeaselHandler::AddSession(LPWSTR buffer, EatLine eat) {
  if (m_disabled) {
    DLOG(INFO) << "Trying to resume service.";
    EndMaintenance();
    if (m_disabled)
      return 0;
  }
  const WeaselSessionId ipc_id =
      weasel_sessions_create(m_sessions.get(), m_engine.get());
  if (!ipc_id)
    return 0;
  const auto session_id = to_session_id(ipc_id);
  std::erase_if(m_session_styles, [&](const auto& entry) {
    return entry.first != 0 && !to_session_id(entry.first);
  });
  DLOG(INFO) << "Add session: created session_id = " << session_id
             << ", ipc_id = " << ipc_id;
  auto& session_style = get_session_style(ipc_id);
  session_style = m_base_style;
  _ReadClientInfo(ipc_id, buffer);

  engine::WithStatus(
      m_engine.get(), session_id, [&](const WeaselStatusView& status) {
        std::string schema_id = status.schema_id ? status.schema_id : "";
        m_last_schema_id = schema_id;
        _LoadSchemaSpecificSettings(ipc_id, schema_id);
        _LoadAppInlinePreeditSet(ipc_id, true);
        _UpdateInlinePreeditStatus(ipc_id);
        _RefreshTrayIcon(session_id);
        weasel_sessions_record_ascii(m_sessions.get(), ipc_id,
                                     status.ascii_mode);
        weasel_sessions_set_synced(m_sessions.get(), ipc_id, false);
      });
  m_ui->style() = session_style;
  // show session's welcome message :-) if any
  if (eat) {
    _Respond(ipc_id, eat);
  }
  m_adding_session = true;
  _UpdateUI(ipc_id);
  m_adding_session = false;
  set_active_session(ipc_id);
  return ipc_id;
}

DWORD RimeWithWeaselHandler::RemoveSession(WeaselSessionId ipc_id) {
  if (m_ui)
    m_ui->Hide();
  if (m_disabled)
    return 0;
  DLOG(INFO) << "Remove session: session_id = " << to_session_id(ipc_id);
  // TODO: force committing? otherwise current composition would be lost
  weasel_sessions_remove(m_sessions.get(), m_engine.get(), ipc_id);
  m_session_styles.erase(ipc_id);
  return 0;
}

BOOL RimeWithWeaselHandler::ProcessKeyEvent(KeyEvent keyEvent,
                                            WeaselSessionId ipc_id,
                                            EatLine eat) {
  DLOG(INFO) << "Process key event: keycode = " << keyEvent.keycode
             << ", mask = " << keyEvent.mask << ", ipc_id = " << ipc_id;
  if (m_disabled)
    return FALSE;
  RimeSessionId session_id = to_session_id(ipc_id);
  Bool handled = weasel_engine_process_key(m_engine.get(), session_id,
                                           keyEvent.keycode, keyEvent.mask);
  _Respond(ipc_id, eat);
  _UpdateUI(ipc_id);
  set_active_session(ipc_id);
  return (BOOL)handled;
}

void RimeWithWeaselHandler::CommitComposition(WeaselSessionId ipc_id) {
  DLOG(INFO) << "Commit composition: ipc_id = " << ipc_id;
  if (m_disabled)
    return;
  weasel_engine_commit(m_engine.get(), to_session_id(ipc_id));
  _UpdateUI(ipc_id);
  set_active_session(ipc_id);
}

void RimeWithWeaselHandler::ClearComposition(WeaselSessionId ipc_id) {
  DLOG(INFO) << "Clear composition: ipc_id = " << ipc_id;
  if (m_disabled)
    return;
  weasel_engine_clear(m_engine.get(), to_session_id(ipc_id));
  _UpdateUI(ipc_id);
  set_active_session(ipc_id);
}

void RimeWithWeaselHandler::SelectCandidateOnCurrentPage(
    size_t index,
    WeaselSessionId ipc_id) {
  DLOG(INFO) << "select candidate on current page, ipc_id = " << ipc_id
             << ", index = " << index;
  if (m_disabled)
    return;
  weasel_engine_select(m_engine.get(), to_session_id(ipc_id), index);
}

bool RimeWithWeaselHandler::HighlightCandidateOnCurrentPage(
    size_t index,
    WeaselSessionId ipc_id,
    EatLine eat) {
  DLOG(INFO) << "highlight candidate on current page, ipc_id = " << ipc_id
             << ", index = " << index;
  bool res =
      weasel_engine_highlight(m_engine.get(), to_session_id(ipc_id), index);
  _Respond(ipc_id, eat);
  _UpdateUI(ipc_id);
  return res;
}

bool RimeWithWeaselHandler::ChangePage(bool backward,
                                       WeaselSessionId ipc_id,
                                       EatLine eat) {
  DLOG(INFO) << "change page, ipc_id = " << ipc_id
             << (backward ? "backward" : "foreward");
  bool res = weasel_engine_change_page(m_engine.get(), to_session_id(ipc_id),
                                       backward);
  _Respond(ipc_id, eat);
  _UpdateUI(ipc_id);
  return res;
}

void RimeWithWeaselHandler::FocusIn(DWORD client_caps, WeaselSessionId ipc_id) {
  DLOG(INFO) << "Focus in: ipc_id = " << ipc_id
             << ", client_caps = " << client_caps;
  if (m_disabled)
    return;
  _UpdateUI(ipc_id);
  set_active_session(ipc_id);
}

void RimeWithWeaselHandler::FocusOut(DWORD param, WeaselSessionId ipc_id) {
  DLOG(INFO) << "Focus out: ipc_id = " << ipc_id;
  if (m_ui)
    m_ui->Hide();
  set_active_session(0);
  if (!m_disabled)
    weasel_engine_cleanup_stale_sessions(m_engine.get());
}

void RimeWithWeaselHandler::UpdateInputPosition(RECT const& rc,
                                                WeaselSessionId ipc_id) {
  DLOG(INFO) << "Update input position: (" << rc.left << ", " << rc.top
             << "), ipc_id = " << ipc_id
             << ", active_session = " << active_session();
  if (m_ui)
    m_ui->UpdateInputPosition(rc);
  if (m_disabled)
    return;
  if (active_session() != ipc_id) {
    _UpdateUI(ipc_id);
    set_active_session(ipc_id);
  }
}

void RimeWithWeaselHandler::_ReadClientInfo(WeaselSessionId ipc_id,
                                            LPWSTR buffer) {
  std::string app_name;
  // parse request text
  std::wispanstream bs(std::span{buffer, WEASEL_IPC_BUFFER_LENGTH});
  std::wstring line;
  while (bs.good()) {
    std::getline(bs, line);
    if (!bs.good())
      break;
    // file ends
    if (line == L".")
      break;
    const std::wstring kClientAppKey = L"session.client_app=";
    if (line.starts_with(kClientAppKey)) {
      std::wstring lwr = line;
      to_lower(lwr);
      app_name = wtou8(lwr.substr(kClientAppKey.length()));
    }
  }
  auto& session_style = get_session_style(ipc_id);
  RimeSessionId session_id = to_session_id(ipc_id);
  // set app specific options
  if (!app_name.empty()) {
    weasel_engine_set_property(m_engine.get(), session_id, "client_app",
                               app_name.c_str());

    auto it = m_app_options.find(app_name);
    if (it != m_app_options.end()) {
      AppOptions& options(m_app_options[it->first]);
      for (const auto& pair : options) {
        DLOG(INFO) << "set app option: " << pair.first << " = " << pair.second;
        weasel_engine_set_option(m_engine.get(), session_id, pair.first.c_str(),
                                 Bool(pair.second));
      }
    }
  }
  // inline preedit
  bool inline_preedit = session_style.inline_preedit;
  weasel_engine_set_option(m_engine.get(), session_id, "inline_preedit",
                           Bool(inline_preedit));
  // show soft cursor on weasel panel but not inline
  weasel_engine_set_option(m_engine.get(), session_id, "soft_cursor",
                           Bool(!inline_preedit));
}

void RimeWithWeaselHandler::SetOption(WeaselSessionId ipc_id,
                                      const std::string& opt,
                                      bool val) {
  weasel_sessions_set_option(m_sessions.get(), m_engine.get(), ipc_id,
                             opt.c_str(), val);
  // refresh UI (and tray icon) so the option change takes effect immediately,
  // e.g. when toggling ascii_mode from the TSF language bar
  _UpdateUI(ipc_id ? ipc_id : active_session());
}
