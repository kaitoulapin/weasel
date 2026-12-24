module;
#include <windows.h>
#include <WeaselIPC.h>
#include <WeaselUI.h>
#include <weasel_engine_response.h>

module weasel.engine.native;
import std;

bool native_engine_handler::_Respond(WeaselSessionId ipc_id, EatLine eat) {
  std::wstring header, body;
  return weasel::engine::BuildResponse(m_state.engine, m_state.registry, ipc_id,
                                       get_session_style(ipc_id), header,
                                       body) &&
         eat(header) && eat(body);
}
