#pragma once

#include <cstdint>

namespace weasel {
// The legacy request parameter is a 16-bit keysym and a 16-bit modifier word.
struct key_event {
  static constexpr unsigned field_bits = 16;
  std::uint32_t keycode : field_bits{};
  std::uint32_t mask : field_bits{};

  constexpr key_event() = default;
  constexpr key_event(std::uint32_t code, std::uint32_t modifiers) noexcept
      : keycode(static_cast<std::uint16_t>(code)),
        mask(static_cast<std::uint16_t>(modifiers)) {}
  explicit constexpr key_event(std::uint32_t value) noexcept
      : key_event(value, value >> field_bits) {}

  [[nodiscard]] constexpr std::uint32_t packed() const noexcept {
    return (static_cast<std::uint32_t>(mask) << field_bits) | keycode;
  }
};
static_assert(sizeof(key_event) == sizeof(std::uint32_t));
}  // namespace weasel
