module;
#include <windows.h>
#include <WeaselIPC.h>
#include <WeaselUI.h>
#include <weasel_engine_response.h>

module weasel.engine;
import std;

bool RimeWithWeaselHandler::_Respond(WeaselSessionId ipc_id, EatLine eat) {
  std::wstring header, body;
  return weasel::engine::BuildResponse(m_engine.get(), m_sessions.get(), ipc_id,
                                       get_session_style(ipc_id), header,
                                       body) &&
         eat(header) && eat(body);
}
