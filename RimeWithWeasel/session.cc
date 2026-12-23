module;
#include <windows.h>
#include <WeaselIPC.h>
#include <WeaselUI.h>
#include <weasel_engine_dispatch.h>
#include <weasel_session_registry.h>

module weasel.engine;
import std;

using namespace weasel;

void RimeWithWeaselHandler::apply_engine_effects(DWORD ipc_id,
                                                 std::uint32_t effects,
                                                 EatLine eat) {
  if (effects & WeaselDispatchEffect::Respond)
    _Respond(ipc_id, eat);
  if (effects & WeaselDispatchEffect::Refresh)
    _UpdateUI(ipc_id);
  if (effects & WeaselDispatchEffect::EraseStyle)
    m_session_styles.erase(ipc_id);
}

bool RimeWithWeaselHandler::prepare_session_style(DWORD ipc_id) {
  std::erase_if(m_session_styles, [&](const auto& entry) {
    return entry.first != 0 && !to_session_id(entry.first);
  });
  auto& style = get_session_style(ipc_id);
  style = m_base_style;
  return style.inline_preedit;
}

void RimeWithWeaselHandler::finish_session_style(DWORD ipc_id, EatLine eat) {
  _RefreshSessionStyle(ipc_id, true);
  m_ui->style() = get_session_style(ipc_id);
  if (eat)
    _Respond(ipc_id, eat);
  _UpdateUI(ipc_id, true);
}

void RimeWithWeaselHandler::hide_candidates() {
  if (m_ui)
    m_ui->Hide();
}

void RimeWithWeaselHandler::move_candidates(const RECT& rc) {
  if (m_ui)
    m_ui->UpdateInputPosition(rc);
}

void RimeWithWeaselHandler::clear_session_styles() {
  m_session_styles.clear();
}

void RimeWithWeaselHandler::SetOption(WeaselSessionId ipc_id,
                                      const std::string& opt,
                                      bool val) {
  // Local WM_COMMAND uses the same engine plan. IPC ASCII commands now go
  // directly through Rust and never round-trip through this adapter.
  const WeaselDispatchRequest request{.command = WeaselCommand::SetOption,
                                      .id = ipc_id,
                                      .value = val,
                                      .name = opt.c_str()};
  WeaselDispatchResult result{};
  if (weasel_dispatch(m_state.engine, m_state.registry, &request, &result))
    apply_engine_effects(result.target, result.effects, {});
}
