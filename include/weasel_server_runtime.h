#pragma once

#include <cstddef>
#include <cstdint>
#include <weasel_engine_binding.h>

extern "C" {

struct weasel_server_runtime;
struct weasel_native_position {
  std::int32_t left, top, right, bottom;
};
struct weasel_native_request {
  std::uint32_t command_id, parameter, session_id;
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

struct weasel_native_ui {
  int (*session_effects)(void*,
                         const weasel_native_request*,
                         std::uint32_t,
                         std::uint32_t,
                         int);
  weasel_native_effect hide_candidates;
  weasel_native_call move_candidates;
  int (*prepare_session)(void*, std::uint32_t, int*);
  int (*normalize_app)(void*,
                       const wchar_t*,
                       std::size_t,
                       char*,
                       std::size_t,
                       std::size_t*);
  int (*finish_session)(void*, std::uint32_t, void*);
  weasel_native_effect clear_styles;
  int (*service_environment)(void*, weasel_service_environment*);
  int (*apply_base_layer)(void*,
                          const WeaselConfig*,
                          WeaselStyleLayer,
                          const char*);
  weasel_native_effect warmup_base_style;
};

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
  void (*listener_failed)(void*, std::uint32_t);
  weasel_native_ui ui;
};

weasel_server_runtime* weasel_server_runtime_create();
void weasel_server_runtime_free(weasel_server_runtime*);
// Only before starting the listener; prepares and owns all engine state.
weasel_engine_view weasel_server_prepare_engine(weasel_server_runtime*,
                                                const WeaselRuntimeTraits*,
                                                std::uint32_t pid);
int weasel_server_try_effect(const weasel_server_runtime*,
                             weasel_native_effect,
                             void* context);
// Name and callback table are copied. Context remains valid until stop.
std::uint32_t weasel_server_start(const weasel_server_runtime*,
                                  const wchar_t* name,
                                  std::size_t name_len,
                                  const weasel_server_callbacks*,
                                  weasel_server_options options,
                                  void* context);
// Cancels and joins the listener, pumping sent window messages on the caller.
std::uint32_t weasel_server_stop(const weasel_server_runtime*);
}
