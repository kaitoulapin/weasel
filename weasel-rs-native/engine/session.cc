module;
#include <weasel_engine_abi.h>
#include <windows.h>
#include <WeaselIPC.h>
#include <WeaselUI.h>
#include <weasel_style_bridge.h>

module weasel.engine.native;
import std;
import weasel.engine.adapter;
import weasel.style.snapshot;

using namespace weasel;

void native_engine_handler::apply_engine_effects(DWORD ipc_id,
                                                 std::uint32_t effects,
                                                 EatLine eat) {
  if (engine::has_effect(effects, engine::dispatch_effect::reload_style)) {
    refresh_session_style(ipc_id, false);
    if (ui_) {
      ui_->style() = style_data::render_style(get_session_style(ipc_id));
      ui_->style().independent_render_mode = independent_render_mode_;
    }
  }
  if (engine::has_effect(effects, engine::dispatch_effect::respond))
    respond(ipc_id, eat);
  if (engine::has_effect(effects, engine::dispatch_effect::refresh))
    update_ui(ipc_id);
  if (engine::has_effect(effects, engine::dispatch_effect::erase_style))
    session_styles_.erase(ipc_id);
}

bool native_engine_handler::prepare_session_style(DWORD ipc_id) {
  std::erase_if(session_styles_, [&](const auto& entry) {
    return entry.first != 0 && !to_session_id(entry.first);
  });
  auto& style = get_session_style(ipc_id);
  style = style_data::clone_style(base_style_);
  return style.values.inline_preedit;
}

void native_engine_handler::finish_session_style(DWORD ipc_id, EatLine eat) {
  refresh_session_style(ipc_id, true);
  ui_->style() = style_data::render_style(get_session_style(ipc_id));
  ui_->style().independent_render_mode = independent_render_mode_;
  if (eat)
    respond(ipc_id, eat);
  update_ui(ipc_id, true);
}

void native_engine_handler::hide_candidates() {
  if (ui_)
    ui_->Hide();
}

void native_engine_handler::move_candidates(const RECT& rc) {
  if (ui_)
    ui_->UpdateInputPosition(rc);
}

void native_engine_handler::clear_session_styles() {
  session_styles_.clear();
}

void native_engine_handler::set_ascii_mode(ipc_session_id ipc_id,
                                           bool enabled) {
  // The local window command uses the same Rust plan as IPC ASCII mode.
  if (const auto target = engine::request_ascii_mode(
          state_.engine, state_.registry, ipc_id, enabled))
    update_ui(*target);
}
