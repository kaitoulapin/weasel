#pragma once
#include <cstdint>
#include <cstddef>
#include <rime_api.h>

#include <weasel_engine_bridge.h>
#include <cstring>

inline rust::Slice<const std::uint8_t> engine_key(const char* key) noexcept {
  if (!key)
    return {};
  return {reinterpret_cast<const std::uint8_t*>(key), std::strlen(key) + 1};
}

inline bool weasel_engine_option(const WeaselEngine* engine,
                                 RimeSessionId id,
                                 const char* name) noexcept {
  return engine && engine_option(*engine, id, engine_key(name));
}

// Read-only status view borrowed during native presentation.
struct WeaselStatusView {
  const char* schema_id;
  const char* schema_name;
  int ascii_mode, composing, disabled, full_shape;
  int simplified, traditional, ascii_punct;
};
