#pragma once
#include <weasel_engine.h>

// Rust-owned IPC identities and non-visual per-session state.
inline RimeSessionId weasel_sessions_lookup(
    const WeaselSessionRegistry* registry,
    std::uint32_t id) noexcept {
  return registry ? session_lookup(*registry, id) : 0;
}
inline std::uint32_t weasel_sessions_active(
    const WeaselSessionRegistry* registry) noexcept {
  return registry ? active_session(*registry) : 0;
}
