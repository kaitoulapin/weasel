module;
#include <ipc/key_event.h>
#include <windows.h>
#include <array>
#include <cstdint>

module weasel.tsf.key_translation;
import std;

namespace weasel {
namespace {
constexpr BYTE key_down = 0x80;
constexpr BYTE toggled = 0x01;
constexpr std::uint32_t right_shift_scan_code = 0x36;
constexpr int translated_buffer_length = 8;

keysym translate_keysym(UINT virtual_key, win32_key_message message) {
  switch (virtual_key) {
    case VK_BACK:
      return keysym::backspace;
    case VK_TAB:
      return keysym::tab;
    case VK_CLEAR:
      return keysym::clear;
    case VK_RETURN: {
      if (message.is_extended())
        return keysym::keypad_enter;
      else
        return keysym::enter;
    }
    case VK_SHIFT: {
      if (message.scan_code() == right_shift_scan_code)
        return keysym::shift_right;
      else
        return keysym::shift_left;
    }
    case VK_CONTROL: {
      if (message.is_extended())
        return keysym::control_right;
      else
        return keysym::control_left;
    }
    case VK_MENU:
      return keysym::alt_left;
    case VK_PAUSE:
      return keysym::pause;
    case VK_CAPITAL:
      return keysym::caps_lock;

    case VK_KANA:
      return keysym::hiragana_katakana;
    case VK_KANJI:
      return keysym::kanji;

    case VK_ESCAPE:
      return keysym::escape;

    case VK_CONVERT:
      return keysym::henkan;
    case VK_NONCONVERT:
      return keysym::muhenkan;

    case VK_SPACE:
      return keysym::space;
    case VK_PRIOR:
      return keysym::page_up;
    case VK_NEXT:
      return keysym::page_down;
    case VK_END:
      return keysym::end;
    case VK_HOME:
      return keysym::home;
    case VK_LEFT:
      return keysym::left;
    case VK_UP:
      return keysym::up;
    case VK_RIGHT:
      return keysym::right;
    case VK_DOWN:
      return keysym::down;
    case VK_SELECT:
      return keysym::select;
    case VK_PRINT:
      return keysym::print;
    case VK_EXECUTE:
      return keysym::execute;
    case VK_INSERT:
      return keysym::insert;
    case VK_DELETE:
      return keysym::delete_key;
    case VK_HELP:
      return keysym::help;

    case VK_LWIN:
      return keysym::meta_left;
    case VK_RWIN:
      return keysym::meta_right;
    case VK_NUMPAD0:
      return keysym::keypad_0;
    case VK_NUMPAD1:
      return keysym::keypad_1;
    case VK_NUMPAD2:
      return keysym::keypad_2;
    case VK_NUMPAD3:
      return keysym::keypad_3;
    case VK_NUMPAD4:
      return keysym::keypad_4;
    case VK_NUMPAD5:
      return keysym::keypad_5;
    case VK_NUMPAD6:
      return keysym::keypad_6;
    case VK_NUMPAD7:
      return keysym::keypad_7;
    case VK_NUMPAD8:
      return keysym::keypad_8;
    case VK_NUMPAD9:
      return keysym::keypad_9;
    case VK_MULTIPLY:
      return keysym::keypad_multiply;
    case VK_ADD:
      return keysym::keypad_add;
    case VK_SEPARATOR:
      return keysym::keypad_separator;
    case VK_SUBTRACT:
      return keysym::keypad_subtract;
    case VK_DECIMAL:
      return keysym::keypad_decimal;
    case VK_DIVIDE:
      return keysym::keypad_divide;
    case VK_F1:
      return keysym::f1;
    case VK_F2:
      return keysym::f2;
    case VK_F3:
      return keysym::f3;
    case VK_F4:
      return keysym::f4;
    case VK_F5:
      return keysym::f5;
    case VK_F6:
      return keysym::f6;
    case VK_F7:
      return keysym::f7;
    case VK_F8:
      return keysym::f8;
    case VK_F9:
      return keysym::f9;
    case VK_F10:
      return keysym::f10;
    case VK_F11:
      return keysym::f11;
    case VK_F12:
      return keysym::f12;
    case VK_F13:
      return keysym::f13;
    case VK_F14:
      return keysym::f14;
    case VK_F15:
      return keysym::f15;
    case VK_F16:
      return keysym::f16;
    case VK_F17:
      return keysym::f17;
    case VK_F18:
      return keysym::f18;
    case VK_F19:
      return keysym::f19;
    case VK_F20:
      return keysym::f20;
    case VK_F21:
      return keysym::f21;
    case VK_F22:
      return keysym::f22;
    case VK_F23:
      return keysym::f23;
    case VK_F24:
      return keysym::f24;

    case VK_NUMLOCK:
      return keysym::num_lock;
    case VK_SCROLL:
      return keysym::scroll_lock;

    case VK_LSHIFT:
      return keysym::shift_left;
    case VK_RSHIFT:
      return keysym::shift_right;
    case VK_LCONTROL:
      return keysym::control_left;
    case VK_RCONTROL:
      return keysym::control_right;
    case VK_LMENU:
      return keysym::alt_left;
    case VK_RMENU:
      return keysym::alt_right;

    case VK_OEM_AUTO:
      return keysym::zenkaku_hankaku;
    case VK_OEM_ENLW:
      return keysym::zenkaku_hankaku;
  }
  return keysym::none;
}

}  // namespace

bool convert_key_event(UINT virtual_key,
                       win32_key_message message,
                       const win32_keyboard_state& state,
                       key_event& result) {
  result.mask = 0;
  if ((state.at(VK_SHIFT) & key_down) != 0)
    result.mask |= modifier_mask(key_modifier::shift);
  if ((state.at(VK_CAPITAL) & toggled) != 0)
    result.mask |= modifier_mask(key_modifier::lock);
  if ((state.at(VK_CONTROL) & key_down) != 0)
    result.mask |= modifier_mask(key_modifier::control);
  if ((state.at(VK_MENU) & key_down) != 0)
    result.mask |= modifier_mask(key_modifier::alt);
  if (message.is_key_up())
    result.mask |= modifier_mask(key_modifier::release);

  if (virtual_key == VK_CAPITAL && !message.is_key_up()) {
    // Rime expects the CapsLock keysym before the modifier changes.
    result.mask ^= modifier_mask(key_modifier::lock);
  }

  const auto code = translate_keysym(virtual_key, message);
  if (code != keysym::none) {
    result.keycode = keysym_code(code);
    return true;
  }

  // Keep ToUnicodeEx's existing translation flags, but hold the scratch
  // buffer on the current call rather than sharing it across TSF apartments.
  auto table = state;
  table.at(VK_CONTROL) = 0;
  table.at(VK_MENU) = 0;
  std::array<WCHAR, translated_buffer_length> buffer{};
  const int count =
      ToUnicodeEx(virtual_key, message.packed(), table.data(), buffer.data(),
                  translated_buffer_length, 0, nullptr);
  if (count == 1) {
    result.keycode = static_cast<std::uint16_t>(buffer.front());
    return true;
  }

  result.keycode = 0;
  return false;
}
}  // namespace weasel
