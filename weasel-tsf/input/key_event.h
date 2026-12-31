#pragma once

#include <ipc/key_event.h>
#include <windows.h>
#include <array>
#include <cstdint>
#include <utility>

namespace weasel {
// The Win32 keyboard-message lParam is an exact 32-bit value, even on x64.
// These named offsets and masks follow its documented wire layout.
class win32_key_message {
 public:
  explicit constexpr win32_key_message(LPARAM message) noexcept
      : message_(static_cast<std::uint32_t>(message)) {}

  [[nodiscard]] constexpr std::uint32_t repeat_count() const noexcept {
    return message_ & repeat_mask;
  }
  [[nodiscard]] constexpr std::uint32_t scan_code() const noexcept {
    return (message_ >> scan_shift) & scan_mask;
  }
  [[nodiscard]] constexpr bool is_extended() const noexcept {
    return flag(extended_shift);
  }
  [[nodiscard]] constexpr std::uint32_t reserved() const noexcept {
    return (message_ >> reserved_shift) & reserved_mask;
  }
  [[nodiscard]] constexpr bool context_code() const noexcept {
    return flag(context_shift);
  }
  [[nodiscard]] constexpr bool previous_key_state() const noexcept {
    return flag(previous_state_shift);
  }
  [[nodiscard]] constexpr bool is_key_up() const noexcept {
    return flag(transition_shift);
  }
  [[nodiscard]] constexpr std::uint32_t packed() const noexcept {
    return message_;
  }

 private:
  [[nodiscard]] constexpr bool flag(unsigned shift) const noexcept {
    return (message_ & (1u << shift)) != 0;
  }

  static constexpr std::uint32_t repeat_mask = 0xffffu;
  static constexpr std::uint32_t scan_mask = 0xffu;
  static constexpr std::uint32_t reserved_mask = 0xfu;
  static constexpr unsigned scan_shift = 16;
  static constexpr unsigned extended_shift = 24;
  static constexpr unsigned reserved_shift = 25;
  static constexpr unsigned context_shift = 29;
  static constexpr unsigned previous_state_shift = 30;
  static constexpr unsigned transition_shift = 31;
  std::uint32_t message_;
};
static_assert(sizeof(win32_key_message) == sizeof(std::uint32_t));

// Rime consumes X11 keysyms, historically sourced from IBus. Only symbols
// actually emitted by the Windows translator or candidate handling live here.
enum class keysym : std::uint16_t {
  space = 0x020,
  backspace = 0xff08,
  tab = 0xff09,
  clear = 0xff0b,
  enter = 0xff0d,
  pause = 0xff13,
  scroll_lock = 0xff14,
  escape = 0xff1b,
  delete_key = 0xffff,
  kanji = 0xff21,
  muhenkan = 0xff22,
  henkan = 0xff23,
  hiragana_katakana = 0xff27,
  zenkaku_hankaku = 0xff2a,
  home = 0xff50,
  left = 0xff51,
  up = 0xff52,
  right = 0xff53,
  down = 0xff54,
  page_up = 0xff55,
  page_down = 0xff56,
  end = 0xff57,
  select = 0xff60,
  print = 0xff61,
  execute = 0xff62,
  insert = 0xff63,
  help = 0xff6a,
  num_lock = 0xff7f,
  keypad_enter = 0xff8d,
  keypad_multiply = 0xffaa,
  keypad_add = 0xffab,
  keypad_separator = 0xffac,
  keypad_subtract = 0xffad,
  keypad_decimal = 0xffae,
  keypad_divide = 0xffaf,
  keypad_0 = 0xffb0,
  keypad_1 = 0xffb1,
  keypad_2 = 0xffb2,
  keypad_3 = 0xffb3,
  keypad_4 = 0xffb4,
  keypad_5 = 0xffb5,
  keypad_6 = 0xffb6,
  keypad_7 = 0xffb7,
  keypad_8 = 0xffb8,
  keypad_9 = 0xffb9,
  f1 = 0xffbe,
  f2 = 0xffbf,
  f3 = 0xffc0,
  f4 = 0xffc1,
  f5 = 0xffc2,
  f6 = 0xffc3,
  f7 = 0xffc4,
  f8 = 0xffc5,
  f9 = 0xffc6,
  f10 = 0xffc7,
  f11 = 0xffc8,
  f12 = 0xffc9,
  f13 = 0xffca,
  f14 = 0xffcb,
  f15 = 0xffcc,
  f16 = 0xffcd,
  f17 = 0xffce,
  f18 = 0xffcf,
  f19 = 0xffd0,
  f20 = 0xffd1,
  f21 = 0xffd2,
  f22 = 0xffd3,
  f23 = 0xffd4,
  f24 = 0xffd5,
  shift_left = 0xffe1,
  shift_right = 0xffe2,
  control_left = 0xffe3,
  control_right = 0xffe4,
  caps_lock = 0xffe5,
  meta_left = 0xffe7,
  meta_right = 0xffe8,
  alt_left = 0xffe9,
  alt_right = 0xffea,
  none = 0,
};

[[nodiscard]] constexpr std::uint16_t keysym_code(keysym value) noexcept {
  return std::to_underlying(value);
}

// The compact 16-bit modifier word is expanded by the Rust engine (the release
// bit becomes bit 30). Do not change the existing transport flag values.
enum class key_modifier : std::uint16_t {
  shift = 1u << 0,
  lock = 1u << 1,
  control = 1u << 2,
  alt = 1u << 3,
  release = 1u << 14,
};

[[nodiscard]] constexpr std::uint16_t modifier_mask(
    key_modifier value) noexcept {
  return std::to_underlying(value);
}

inline constexpr std::size_t win32_keyboard_state_size = 256;
using win32_keyboard_state = std::array<BYTE, win32_keyboard_state_size>;

[[nodiscard]] bool convert_key_event(UINT virtual_key,
                                     win32_key_message message,
                                     const win32_keyboard_state& state,
                                     key_event& result);
}  // namespace weasel
