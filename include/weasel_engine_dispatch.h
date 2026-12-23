#pragma once
#include <weasel_session_registry.h>

enum WeaselDispatchEffect : uint32_t {
  Respond = 1,
  Refresh = 2,
  Activate = 4,
  EraseStyle = 8
};

extern "C" {
int weasel_engine_set_ascii_mode(const WeaselEngine*,
                                 WeaselSessionRegistry*,
                                 uint32_t id,
                                 int enabled,
                                 uint32_t* target);
int weasel_tray_refresh_delayed(const WeaselEngine*, RimeSessionId);
}
