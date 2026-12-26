module;
#include <weasel_engine_abi.h>
#include <windows.h>
#include <WeaselIPC.h>
#include <WeaselUI.h>

module weasel.engine.native;
import std;
import weasel.engine.adapter;

bool native_engine_handler::respond(ipc_session_id ipc_id, EatLine eat) {
  std::wstring header, body;
  if (!weasel::engine::build_response(state_.engine, state_.registry, ipc_id,
                                      get_session_style(ipc_id), header, body,
                                      independent_render_mode_))
    return false;
  return eat(header) && eat(body);
}
