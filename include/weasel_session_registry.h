#pragma once
#include <weasel_engine.h>

// Rust-owned IPC identities and non-visual per-session state.
struct WeaselSessionRegistry;

extern "C" {
RimeSessionId weasel_sessions_lookup(const WeaselSessionRegistry*, uint32_t);
uint32_t weasel_sessions_active(const WeaselSessionRegistry*);
}
