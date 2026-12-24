#pragma once
#include <weasel_session_registry.h>

enum WeaselDispatchEffect : uint32_t {
  Respond = 1,
  Refresh = 2,
  Activate = 4,
  EraseStyle = 8
};

inline bool weasel_engine_set_ascii_mode(const WeaselEngine* engine,
                                         WeaselSessionRegistry* registry,
                                         std::uint32_t id,
                                         bool enabled,
                                         std::uint32_t* target) noexcept {
  if (!engine || !registry || !target)
    return false;
  *target = set_ascii_mode(*engine, *registry, id, enabled);
  return true;
}
inline bool weasel_tray_refresh_delayed(const WeaselEngine* engine,
                                        RimeSessionId id) noexcept {
  return !engine || tray_refresh_delayed(*engine, id);
}
