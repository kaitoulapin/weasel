module;
#include <weasel_engine_abi.h>
#include <windows.h>
#include <WeaselIPC.h>
#include <WeaselUI.h>

module weasel.engine.native;
import std;
import weasel.engine.adapter;

bool native_engine_handler::_Respond(WeaselSessionId ipc_id, EatLine eat) {
  std::wstring header, body;
  return weasel::engine::build_response(m_state.engine, m_state.registry,
                                        ipc_id, get_session_style(ipc_id),
                                        header, body) &&
         eat(header) && eat(body);
}
