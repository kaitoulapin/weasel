#pragma once

#include <weasel_server_bridge.h>
#include <cstddef>
#include <cstdint>

using weasel_startup_next = StartupNext;

inline StartupNext weasel_server_startup(const wchar_t* command_line,
                                         std::size_t len,
                                         std::uint32_t ascii_enable,
                                         std::uint32_t ascii_disable) noexcept {
  if (!command_line)
    return StartupNext::Failed;
  static_assert(sizeof(wchar_t) == sizeof(std::uint16_t));
  return server_startup(
      {reinterpret_cast<const std::uint16_t*>(command_line), len}, ascii_enable,
      ascii_disable);
}
