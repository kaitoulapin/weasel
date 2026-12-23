#pragma once
#include <weasel_engine.h>

// Rust-owned IPC identities and non-visual per-session state.
struct WeaselSessionRegistry;

extern "C" {
#if defined(WEASEL_ENGINE_TEST_API)
WeaselSessionRegistry* weasel_sessions_new(uint32_t pid);
void weasel_sessions_free(WeaselSessionRegistry*);
uint32_t weasel_sessions_create(WeaselSessionRegistry*, const WeaselEngine*);
#endif
RimeSessionId weasel_sessions_lookup(const WeaselSessionRegistry*, uint32_t);
#if defined(WEASEL_ENGINE_TEST_API)
void weasel_sessions_remove(WeaselSessionRegistry*,
                            const WeaselEngine*,
                            uint32_t);
void weasel_sessions_clear(WeaselSessionRegistry*, const WeaselEngine*);
#endif
uint32_t weasel_sessions_active(const WeaselSessionRegistry*);
#if defined(WEASEL_ENGINE_TEST_API)
void weasel_sessions_set_active(WeaselSessionRegistry*, uint32_t);
void weasel_sessions_set_global_ascii(WeaselSessionRegistry*, int);
void weasel_sessions_record_ascii(WeaselSessionRegistry*, uint32_t, int);
void weasel_sessions_observe_ascii(WeaselSessionRegistry*,
                                   const WeaselEngine*,
                                   uint32_t,
                                   int);
void weasel_sessions_set_option(const WeaselSessionRegistry*,
                                const WeaselEngine*,
                                uint32_t,
                                const char*,
                                int);
int weasel_sessions_synced(const WeaselSessionRegistry*, uint32_t);
void weasel_sessions_set_synced(WeaselSessionRegistry*, uint32_t, int);
#endif
}
