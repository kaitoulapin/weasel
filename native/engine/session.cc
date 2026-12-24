module;
#include <windows.h>
#include <WeaselIPC.h>
#include <WeaselUI.h>
#include <weasel_engine_dispatch.h>
#include <weasel_session_registry.h>
#include <weasel_style_bridge.h>

module weasel.engine.native;
import std;
import weasel.style.snapshot;

using namespace weasel;

void native_engine_handler::apply_engine_effects(DWORD ipc_id,
                                                 std::uint32_t effects,
                                                 EatLine eat) {
  if (effects & WeaselDispatchEffect::Respond)
    _Respond(ipc_id, eat);
  if (effects & WeaselDispatchEffect::Refresh)
    _UpdateUI(ipc_id);
  if (effects & WeaselDispatchEffect::EraseStyle)
    m_session_styles.erase(ipc_id);
}

bool native_engine_handler::prepare_session_style(DWORD ipc_id) {
  std::erase_if(m_session_styles, [&](const auto& entry) {
    return entry.first != 0 && !to_session_id(entry.first);
  });
  auto& style = get_session_style(ipc_id);
  style = style_data::clone_style(m_base_style);
  return style.values.inline_preedit;
}

void native_engine_handler::finish_session_style(DWORD ipc_id, EatLine eat) {
  _RefreshSessionStyle(ipc_id, true);
  m_ui->style() = style_data::render_style(get_session_style(ipc_id));
  if (eat)
    _Respond(ipc_id, eat);
  _UpdateUI(ipc_id, true);
}

void native_engine_handler::hide_candidates() {
  if (m_ui)
    m_ui->Hide();
}

void native_engine_handler::move_candidates(const RECT& rc) {
  if (m_ui)
    m_ui->UpdateInputPosition(rc);
}

void native_engine_handler::clear_session_styles() {
  m_session_styles.clear();
}

void native_engine_handler::set_ascii_mode(WeaselSessionId ipc_id,
                                           bool enabled) {
  // The local window command uses the same Rust plan as IPC ASCII mode.
  std::uint32_t target{};
  if (weasel_engine_set_ascii_mode(m_state.engine, m_state.registry, ipc_id,
                                   enabled, &target))
    _UpdateUI(target);
}
