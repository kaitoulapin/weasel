module;
#include <windows.h>
#include <WeaselIPC.h>
#include <WeaselUI.h>
#include <weasel_engine_dispatch.h>
#include <weasel_engine_policy.h>
#include <weasel_session_registry.h>
#include <weasel_engine_snapshot.h>
#include <WeaselConstants.h>

module weasel.engine;
import std;
import weasel.text;
import weasel.log;

using namespace weasel;

bool RimeWithWeaselHandler::_Dispatch(const WeaselDispatchRequest& request,
                                      EatLine eat) {
  WeaselDispatchResult result{};
  if (!weasel_dispatch(m_engine.get(), m_sessions.get(), &request, &result))
    return false;
  // These effects must run in exactly this order. In particular, activating
  // a client before sending its response changes the existing server behavior.
  apply_engine_effects(result.target, result.effects, eat);
  if (result.effects & WeaselDispatchEffect::Activate)
    set_active_session(result.target);
  if (result.effects & WeaselDispatchEffect::EraseStyle)
    m_session_styles.erase(result.target);
  return result.handled != 0;
}

void RimeWithWeaselHandler::apply_engine_effects(DWORD ipc_id,
                                                 std::uint32_t effects,
                                                 EatLine eat) {
  if (effects & WeaselDispatchEffect::Respond)
    _Respond(ipc_id, eat);
  if (effects & WeaselDispatchEffect::Refresh)
    _UpdateUI(ipc_id);
}

DWORD RimeWithWeaselHandler::AddSession(LPWSTR buffer, EatLine eat) {
  if (_IsDisabled()) {
    weasel::log(weasel::log_level::info) << "Trying to resume service.";
    EndMaintenance();
    if (_IsDisabled())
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
  weasel::log(weasel::log_level::info)
      << "Add session: created session_id = " << session_id
      << ", ipc_id = " << ipc_id;
  auto& session_style = get_session_style(ipc_id);
  session_style = m_base_style;
  _ReadClientInfo(ipc_id, buffer);

  _RefreshSessionStyle(ipc_id, true);
  m_ui->style() = session_style;
  // show session's welcome message :-) if any
  if (eat) {
    _Respond(ipc_id, eat);
  }
  _UpdateUI(ipc_id, true);
  set_active_session(ipc_id);
  return ipc_id;
}

DWORD RimeWithWeaselHandler::RemoveSession(WeaselSessionId ipc_id) {
  if (m_ui)
    m_ui->Hide();
  weasel::log(weasel::log_level::info) << "Remove session: ipc_id = " << ipc_id;
  _Dispatch({WeaselCommand::Remove, ipc_id});
  return 0;
}

void RimeWithWeaselHandler::FocusOut(DWORD param, WeaselSessionId ipc_id) {
  weasel::log(weasel::log_level::info) << "Focus out: ipc_id = " << ipc_id;
  if (m_ui)
    m_ui->Hide();
  _Dispatch({WeaselCommand::FocusOut, ipc_id});
}

void RimeWithWeaselHandler::UpdateInputPosition(RECT const& rc,
                                                WeaselSessionId ipc_id) {
  weasel::log(weasel::log_level::info)
      << "Update input position: (" << rc.left << ", " << rc.top
      << "), ipc_id = " << ipc_id;
  if (m_ui)
    m_ui->UpdateInputPosition(rc);
  _Dispatch({WeaselCommand::Position, ipc_id});
}

void RimeWithWeaselHandler::_ReadClientInfo(WeaselSessionId ipc_id,
                                            LPWSTR buffer) {
  std::string app_name;
  size_t offset = 0, length = 0;
  if (weasel_client_app_span(buffer, WEASEL_IPC_BUFFER_LENGTH, &offset,
                             &length)) {
    // Preserve the native locale-dependent folding (including non-ASCII names).
    std::wstring name(buffer + offset, length);
    to_lower(name);
    app_name = wtou8(name);
  }
  weasel_policy_configure_client(m_policy.get(), m_engine.get(),
                                 to_session_id(ipc_id), app_name.c_str(),
                                 get_session_style(ipc_id).inline_preedit);
}

void RimeWithWeaselHandler::SetOption(WeaselSessionId ipc_id,
                                      const std::string& opt,
                                      bool val) {
  _Dispatch({.command = WeaselCommand::SetOption,
             .id = ipc_id,
             .value = val,
             .name = opt.c_str()});
}
