#pragma once
#include <weasel_engine.h>
#include <WeaselStyleRust.h>
#include <memory>
#include <exception>
#include <type_traits>

// Native configuration resources live in this opaque Rust-owned handle.
struct WeaselConfig;
extern "C" {
WeaselConfig* weasel_engine_config_open(const WeaselEngine*, const char*);
void weasel_engine_config_free(WeaselConfig*);
int weasel_engine_config_bool(const WeaselConfig*, const char*, int*);
int weasel_engine_config_int(const WeaselConfig*, const char*, int*);
int weasel_engine_config_string(const WeaselConfig*,
                                const char*,
                                char*,
                                size_t);
}

namespace weasel::engine {
using ConfigPtr =
    std::unique_ptr<WeaselConfig, decltype(&weasel_engine_config_free)>;

inline ConfigPtr OpenConfig(const WeaselEngine* engine, const char* id) {
  return ConfigPtr(weasel_engine_config_open(engine, id),
                   weasel_engine_config_free);
}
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

}  // namespace weasel::engine
