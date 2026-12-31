#pragma once

#include <cstddef>
#include <cstdint>
#include <optional>
#include <string>

extern "C" std::uint8_t weasel_style_parse_color(const std::uint8_t* data,
                                                 std::size_t size,
                                                 std::int32_t format,
                                                 std::uint32_t* result);

namespace weasel {
// Read-only settings access, shared by the native preview and the server's
// safe Rust-owned configuration. Adapters retain their handles for the call.
struct style_config_reader {
  const void* context;
  std::optional<std::string> (*string)(const void*, const char*);
  bool (*integer)(const void*, const char*, int*);
  bool (*boolean)(const void*, const char*, int*);
};
}  // namespace weasel
