#pragma once
#include <cstdint>
#include <cstddef>
#include <rime_api.h>

// Borrowed from Rust's Server Runtime in production. Independent owners
// and foreign runtime adapters exist only in the native parity tests.
struct WeaselEngine;
extern "C" {
#if defined(WEASEL_ENGINE_TEST_API)
WeaselEngine* weasel_engine_new(const RimeApi* api);
void weasel_engine_free(WeaselEngine* engine);
#endif
// An owned engine returns opaque API-generated identities, not native
// librime addresses. Only the foreign parity adapter uses native IDs.
#if defined(WEASEL_ENGINE_TEST_API)
RimeSessionId weasel_engine_create(const WeaselEngine* engine);
int weasel_engine_find(const WeaselEngine* engine, RimeSessionId id);
int weasel_engine_select_schema(const WeaselEngine* engine,
                                RimeSessionId id,
                                const char* schema);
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
#endif
int weasel_engine_option(const WeaselEngine* engine,
                         RimeSessionId id,
                         const char* name);
#if defined(WEASEL_ENGINE_TEST_API)
void weasel_engine_set_option(const WeaselEngine* engine,
                              RimeSessionId id,
                              const char* name,
                              int enabled);
int weasel_engine_process_key(const WeaselEngine* engine,
                              RimeSessionId id,
                              uint16_t code,
                              uint16_t modifiers);
#endif
}

// These views borrow Rust-owned snapshots only for the duration of a visitor.
// The candidate accessor is valid exclusively inside the context visitor.
struct WeaselCommitView {
  const char* text;
};
struct WeaselStatusView {
  const char* schema_id;
  const char* schema_name;
  int ascii_mode, composing, disabled, full_shape;
  int simplified, traditional, ascii_punct;
};
struct WeaselContextView {
  const char* preedit;
  const char* commit_preview;
  int length, cursor_pos, sel_start, sel_end;
  size_t num_candidates;
  int page_no, highlighted, is_last_page;
  const void* snapshot;
};
struct WeaselCandidateView {
  const char* text;
  const char* comment;
  const char* label;
  uint16_t label_unit;
};

extern "C" {
#if defined(WEASEL_ENGINE_TEST_API)
int weasel_engine_visit_commit(const WeaselEngine*,
                               RimeSessionId,
                               void*,
                               void (*)(void*, const WeaselCommitView*));
int weasel_engine_visit_status(const WeaselEngine*,
                               RimeSessionId,
                               void*,
                               void (*)(void*, const WeaselStatusView*));
int weasel_engine_visit_context(const WeaselEngine*,
                                RimeSessionId,
                                void*,
                                void (*)(void*, const WeaselContextView*));
int weasel_engine_candidate_at(const WeaselContextView*,
                               size_t,
                               WeaselCandidateView*);
#endif
}
