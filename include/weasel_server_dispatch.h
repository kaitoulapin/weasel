#pragma once

#include <weasel_ipc_server.h>

extern "C" {

struct weasel_server_dispatcher;
struct weasel_native_position {
  std::int32_t left, top, right, bottom;
};
struct weasel_native_request {
  std::uint32_t parameter, session_id;
  std::uint16_t keycode, modifiers;
  weasel_native_position position;
  const std::uint8_t* body;
  std::size_t body_len;
  void* reply;
};

// Native callbacks are synchronous and must not unwind or retain requests.
using weasel_native_call = int (*)(void*,
                                   const weasel_native_request*,
                                   std::uint32_t*);
using weasel_native_effect = int (*)(void*);

struct weasel_server_callbacks {
  weasel_native_call find_session;
  weasel_native_call start_session;
  weasel_native_call end_session;
  weasel_native_call process_key;
  weasel_native_call focus_in;
  weasel_native_call focus_out;
  weasel_native_call input_position;
  weasel_native_call start_maintenance;
  weasel_native_call end_maintenance;
  weasel_native_call commit_composition;
  weasel_native_call clear_composition;
  weasel_native_call select_candidate;
  weasel_native_call highlight_candidate;
  weasel_native_call change_page;
  weasel_native_call tray_command;
  weasel_native_effect shutdown;
};

weasel_server_dispatcher* weasel_server_dispatcher_create();
void weasel_server_dispatcher_free(weasel_server_dispatcher*);
int weasel_server_try_effect(const weasel_server_dispatcher*,
                             weasel_native_effect,
                             void* context);
std::uint32_t weasel_server_listen(const weasel_server_dispatcher*,
                                   const wchar_t* name,
                                   std::size_t name_len,
                                   const WeaselPipeStop*,
                                   const weasel_server_callbacks*,
                                   void* context);
}
