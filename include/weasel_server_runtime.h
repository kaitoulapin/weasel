#pragma once

#include <cstddef>
#include <cstdint>
#include <weasel_engine_binding.h>
#include <weasel_server_bridge.h>

using weasel_server_runtime = ServerRuntime;

extern "C" {
struct weasel_server_window;
struct weasel_system_palette {
  std::uint32_t colors[9];
};
struct weasel_server_window_callbacks {
  int (*created)(void*, std::intptr_t, const weasel_system_palette*);
  void (*destroyed)(void*);
  void (*closed)(void*);
  void (*end_session)(void*);
  int (*refresh_theme)(void*, const weasel_system_palette*);
  int (*command)(void*, std::size_t, std::intptr_t);
  void (*refresh_tray)(void*);
};
struct weasel_server_window_options {
  std::uint32_t notify, ascii_enable, ascii_disable;
};
weasel_server_window* weasel_server_window_create(
    const weasel_server_runtime*,
    void*,
    const wchar_t*,
    std::size_t,
    const weasel_server_window_callbacks*,
    weasel_server_window_options,
    std::uint32_t* error);
void weasel_server_window_free(weasel_server_window*);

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
  // Production delegates only non-engine tray commands; the engine-free
  // test host uses this single callback to exercise all wire commands.
  weasel_native_call request;
  weasel_native_effect shutdown;
  void (*listener_failed)(void*, std::uint32_t);
  weasel_native_ui ui;
};

// Only before starting the listener; prepares and owns all engine state.
weasel_engine_view weasel_server_prepare_engine(weasel_server_runtime*,
                                                const WeaselRuntimeTraits*,
                                                std::uint32_t pid);
// Name and callback table are copied. Context remains valid until stop.
std::uint32_t weasel_server_start(const weasel_server_runtime*,
                                  const wchar_t* name,
                                  std::size_t name_len,
                                  const weasel_server_callbacks*,
                                  weasel_server_options options,
                                  void* context);
}
