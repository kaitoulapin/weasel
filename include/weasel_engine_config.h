#pragma once
#include <weasel_engine.h>
#include <WeaselStyleRust.h>
#include <weasel_config_bridge.h>
#include <cstring>

namespace weasel::engine {
inline rust::Slice<const std::uint8_t> config_key(const char* key) {
  if (!key)
    return {};
  return {reinterpret_cast<const std::uint8_t*>(key), std::strlen(key) + 1};
}

inline StyleConfigReader StyleReader(const WeaselConfig* config) {
  return {
      config,
      [](const void* context, const char* key, char* buffer, size_t size) {
        return static_cast<const WeaselConfig*>(context)->string(
            config_key(key), {reinterpret_cast<std::uint8_t*>(buffer), size});
      },
      [](const void* context, const char* key, int* output) {
        const auto value =
            static_cast<const WeaselConfig*>(context)->integer(config_key(key));
        if (value.found)
          *output = value.value;
        return value.found;
      },
      [](const void* context, const char* key, int* output) {
        const auto value =
            static_cast<const WeaselConfig*>(context)->boolean(config_key(key));
        if (value.found)
          *output = value.value;
        return value.found;
      }};
}
}  // namespace weasel::engine
