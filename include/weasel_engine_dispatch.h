#pragma once
#include <weasel_session_registry.h>

enum class WeaselCommand : int {
  Find,
  Remove,
  Key,
  Commit,
  Clear,
  Select,
  Highlight,
  Page,
  FocusIn,
  FocusOut,
  Position,
  SetOption
};

enum WeaselDispatchEffect : uint32_t {
  Respond = 1,
  Refresh = 2,
  Activate = 4,
  EraseStyle = 8
};

struct WeaselDispatchRequest {
  WeaselCommand command;
  uint32_t id;
  size_t index = 0;
  uint16_t keycode = 0;
  uint16_t mask = 0;
  int value = 0;
  const char* name = nullptr;
};

struct WeaselDispatchResult {
  uint32_t target;
  uint32_t effects;
  int handled;
};

extern "C" {
int weasel_engine_set_ascii_mode(const WeaselEngine*,
                                 WeaselSessionRegistry*,
                                 uint32_t id,
                                 int enabled,
                                 uint32_t* target);
#if defined(WEASEL_ENGINE_TEST_API)
int weasel_dispatch(const WeaselEngine*,
                    WeaselSessionRegistry*,
                    const WeaselDispatchRequest*,
                    WeaselDispatchResult*);
int weasel_client_app_span(const wchar_t*, size_t, size_t*, size_t*);
#endif
int weasel_tray_refresh_delayed(const WeaselEngine*, RimeSessionId);
}
