#pragma once
#include <weasel_engine.h>
#include <WeaselStyleRust.h>

namespace weasel::engine {
inline StyleConfigReader StyleReader(const WeaselConfig* config) {
  return {
      config,
      [](const void* context, const char* key, char* buffer, size_t size) {
        return static_cast<const WeaselConfig*>(context)->string(
            engine_key(key), {reinterpret_cast<std::uint8_t*>(buffer), size});
      },
      [](const void* context, const char* key, int* output) {
        const auto value =
            static_cast<const WeaselConfig*>(context)->integer(engine_key(key));
        if (value.found)
          *output = value.value;
        return value.found;
      },
      [](const void* context, const char* key, int* output) {
        const auto value =
            static_cast<const WeaselConfig*>(context)->boolean(engine_key(key));
        if (value.found)
          *output = value.value;
        return value.found;
      }};
}
}  // namespace weasel::engine
