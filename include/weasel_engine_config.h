#pragma once
#include <weasel_engine.h>
#include <WeaselStyleRust.h>
#include <memory>
#include <exception>
#include <type_traits>

// Native configuration resources live in this opaque Rust-owned handle.
struct WeaselConfig;
extern "C" {
WeaselConfig* weasel_engine_config_open(const WeaselEngine*,
                                        const char*,
                                        int schema);
void weasel_engine_config_free(WeaselConfig*);
int weasel_engine_config_bool(const WeaselConfig*, const char*, int*);
int weasel_engine_config_int(const WeaselConfig*, const char*, int*);
int weasel_engine_config_string(const WeaselConfig*,
                                const char*,
                                char*,
                                size_t);
#if defined(WEASEL_ENGINE_TEST_API)
int weasel_engine_config_is_map(const WeaselConfig*, const char*);
int weasel_engine_config_visit_entries(const WeaselConfig*,
                                       const char*,
                                       int list,
                                       void*,
                                       int (*)(void*,
                                               const char*,
                                               const char*));
int weasel_engine_get_property(const WeaselEngine*,
                               RimeSessionId,
                               const char*,
                               char*,
                               size_t);
void weasel_engine_set_property(const WeaselEngine*,
                                RimeSessionId,
                                const char*,
                                const char*);
#endif
}

namespace weasel::engine {
using ConfigPtr =
    std::unique_ptr<WeaselConfig, decltype(&weasel_engine_config_free)>;

inline ConfigPtr OpenConfig(const WeaselEngine* engine, const char* id) {
  return ConfigPtr(weasel_engine_config_open(engine, id, 0),
                   weasel_engine_config_free);
}
#if defined(WEASEL_ENGINE_TEST_API)
inline ConfigPtr OpenSchema(const WeaselEngine* engine, const char* id) {
  return ConfigPtr(weasel_engine_config_open(engine, id, 1),
                   weasel_engine_config_free);
}

#endif
// Keep native configuration ownership and all reads within the safe API.
inline StyleConfigReader StyleReader(const WeaselConfig* config) {
  return {config,
          [](const void* context, const char* key, char* buffer, size_t size) {
            return !!weasel_engine_config_string(
                static_cast<const WeaselConfig*>(context), key, buffer, size);
          },
          [](const void* context, const char* key, int* output) {
            return !!weasel_engine_config_int(
                static_cast<const WeaselConfig*>(context), key, output);
          },
          [](const void* context, const char* key, int* output) {
            return !!weasel_engine_config_bool(
                static_cast<const WeaselConfig*>(context), key, output);
          }};
}

#if defined(WEASEL_ENGINE_TEST_API)
// Entries are copied in Rust before the visitor runs. Never let C++ exceptions
// unwind across the C ABI; rethrow once the Rust frame has returned.
template <typename Fn>
bool ForEachEntry(const WeaselConfig* config,
                  const char* path,
                  bool list,
                  Fn&& fn) {
  struct State {
    std::remove_reference_t<Fn>& callback;
    std::exception_ptr error;
  } state{fn, nullptr};
  const bool found = weasel_engine_config_visit_entries(
      config, path, list, &state,
      [](void* user, const char* key, const char* child_path) noexcept -> int {
        auto& state = *static_cast<State*>(user);
        try {
          state.callback(key, child_path);
          return 1;
        } catch (...) {
          state.error = std::current_exception();
          return 0;
        }
      });
  if (state.error)
    std::rethrow_exception(state.error);
  return found;
}
#endif
}  // namespace weasel::engine
