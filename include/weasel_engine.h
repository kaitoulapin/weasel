#pragma once
#include <cstdint>
#include <cstddef>
#include <rime_api.h>

// Opaque Rust session adapter. The native handler owns the Rime runtime
// during migration; the adapter lives for the lifetime of that handler.
struct WeaselEngine;
extern "C" {
WeaselEngine* weasel_engine_new(const RimeApi* api);
void weasel_engine_free(WeaselEngine* engine);
RimeSessionId weasel_engine_create(const WeaselEngine* engine);
int weasel_engine_find(const WeaselEngine* engine, RimeSessionId id);
int weasel_engine_destroy(const WeaselEngine* engine, RimeSessionId id);
int weasel_engine_commit(const WeaselEngine* engine, RimeSessionId id);
void weasel_engine_clear(const WeaselEngine* engine, RimeSessionId id);
int weasel_engine_select(const WeaselEngine* engine,
                         RimeSessionId id,
                         size_t index);
int weasel_engine_highlight(const WeaselEngine* engine,
                            RimeSessionId id,
                            size_t index);
int weasel_engine_change_page(const WeaselEngine* engine,
                              RimeSessionId id,
                              int backward);
int weasel_engine_option(const WeaselEngine* engine,
                         RimeSessionId id,
                         const char* name);
void weasel_engine_set_option(const WeaselEngine* engine,
                              RimeSessionId id,
                              const char* name,
                              int enabled);
void weasel_engine_cleanup_stale_sessions(const WeaselEngine* engine);
int weasel_engine_process_key(const WeaselEngine* engine,
                              RimeSessionId id,
                              uint16_t code,
                              uint16_t modifiers);
}
