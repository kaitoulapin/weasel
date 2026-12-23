#pragma once

#include <cstddef>
#include <cstdint>
#include <string_view>

extern "C" std::uint8_t weasel_style_parse_color(const std::uint8_t* data,
                                                 std::size_t size,
                                                 std::int32_t format,
                                                 std::uint32_t* result);

namespace weasel {
struct UIStyle;

// Read-only settings access, shared by the native preview and the server's
// safe Rust-owned configuration. Adapters retain their handles for the call.
struct StyleConfigReader {
  const void* context;
  bool (*string)(const void*, const char*, char*, size_t);
  bool (*integer)(const void*, const char*, int*);
  bool (*boolean)(const void*, const char*, int*);
};

bool ResolveUIStyle(const StyleConfigReader&,
                    UIStyle&,
                    bool initialize,
                    std::string_view theme,
                    bool colors_only);
}  // namespace weasel
