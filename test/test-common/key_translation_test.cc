#include <gtest/gtest.h>
#include <ipc/key_event.h>
#include <windows.h>
#include <array>
#include <cstdint>

import weasel.tsf.key_translation;

namespace {
struct key_case {
  UINT virtual_key;
  std::uint32_t message;
  std::uint32_t keysym;
};

// Frozen from the pre-cleanup Windows-to-Rime mapping. Numeric expectations
// are intentionally independent of the implementation's names and enums.
constexpr auto mapped_keys = std::to_array<key_case>({
    {VK_BACK, 0x00000000u, 0xff08u},       {VK_TAB, 0x00000000u, 0xff09u},
    {VK_CLEAR, 0x00000000u, 0xff0bu},      {VK_MENU, 0x00000000u, 0xffe9u},
    {VK_PAUSE, 0x00000000u, 0xff13u},      {VK_CAPITAL, 0x00000000u, 0xffe5u},
    {VK_KANA, 0x00000000u, 0xff27u},       {VK_KANJI, 0x00000000u, 0xff21u},
    {VK_ESCAPE, 0x00000000u, 0xff1bu},     {VK_CONVERT, 0x00000000u, 0xff23u},
    {VK_NONCONVERT, 0x00000000u, 0xff22u}, {VK_SPACE, 0x00000000u, 0x0020u},
    {VK_PRIOR, 0x00000000u, 0xff55u},      {VK_NEXT, 0x00000000u, 0xff56u},
    {VK_END, 0x00000000u, 0xff57u},        {VK_HOME, 0x00000000u, 0xff50u},
    {VK_LEFT, 0x00000000u, 0xff51u},       {VK_UP, 0x00000000u, 0xff52u},
    {VK_RIGHT, 0x00000000u, 0xff53u},      {VK_DOWN, 0x00000000u, 0xff54u},
    {VK_SELECT, 0x00000000u, 0xff60u},     {VK_PRINT, 0x00000000u, 0xff61u},
    {VK_EXECUTE, 0x00000000u, 0xff62u},    {VK_INSERT, 0x00000000u, 0xff63u},
    {VK_DELETE, 0x00000000u, 0xffffu},     {VK_HELP, 0x00000000u, 0xff6au},
    {VK_LWIN, 0x00000000u, 0xffe7u},       {VK_RWIN, 0x00000000u, 0xffe8u},
    {VK_NUMPAD0, 0x00000000u, 0xffb0u},    {VK_NUMPAD1, 0x00000000u, 0xffb1u},
    {VK_NUMPAD2, 0x00000000u, 0xffb2u},    {VK_NUMPAD3, 0x00000000u, 0xffb3u},
    {VK_NUMPAD4, 0x00000000u, 0xffb4u},    {VK_NUMPAD5, 0x00000000u, 0xffb5u},
    {VK_NUMPAD6, 0x00000000u, 0xffb6u},    {VK_NUMPAD7, 0x00000000u, 0xffb7u},
    {VK_NUMPAD8, 0x00000000u, 0xffb8u},    {VK_NUMPAD9, 0x00000000u, 0xffb9u},
    {VK_MULTIPLY, 0x00000000u, 0xffaau},   {VK_ADD, 0x00000000u, 0xffabu},
    {VK_SEPARATOR, 0x00000000u, 0xffacu},  {VK_SUBTRACT, 0x00000000u, 0xffadu},
    {VK_DECIMAL, 0x00000000u, 0xffaeu},    {VK_DIVIDE, 0x00000000u, 0xffafu},
    {VK_F1, 0x00000000u, 0xffbeu},         {VK_F2, 0x00000000u, 0xffbfu},
    {VK_F3, 0x00000000u, 0xffc0u},         {VK_F4, 0x00000000u, 0xffc1u},
    {VK_F5, 0x00000000u, 0xffc2u},         {VK_F6, 0x00000000u, 0xffc3u},
    {VK_F7, 0x00000000u, 0xffc4u},         {VK_F8, 0x00000000u, 0xffc5u},
    {VK_F9, 0x00000000u, 0xffc6u},         {VK_F10, 0x00000000u, 0xffc7u},
    {VK_F11, 0x00000000u, 0xffc8u},        {VK_F12, 0x00000000u, 0xffc9u},
    {VK_F13, 0x00000000u, 0xffcau},        {VK_F14, 0x00000000u, 0xffcbu},
    {VK_F15, 0x00000000u, 0xffccu},        {VK_F16, 0x00000000u, 0xffcdu},
    {VK_F17, 0x00000000u, 0xffceu},        {VK_F18, 0x00000000u, 0xffcfu},
    {VK_F19, 0x00000000u, 0xffd0u},        {VK_F20, 0x00000000u, 0xffd1u},
    {VK_F21, 0x00000000u, 0xffd2u},        {VK_F22, 0x00000000u, 0xffd3u},
    {VK_F23, 0x00000000u, 0xffd4u},        {VK_F24, 0x00000000u, 0xffd5u},
    {VK_NUMLOCK, 0x00000000u, 0xff7fu},    {VK_SCROLL, 0x00000000u, 0xff14u},
    {VK_LSHIFT, 0x00000000u, 0xffe1u},     {VK_RSHIFT, 0x00000000u, 0xffe2u},
    {VK_LCONTROL, 0x00000000u, 0xffe3u},   {VK_RCONTROL, 0x00000000u, 0xffe4u},
    {VK_LMENU, 0x00000000u, 0xffe9u},      {VK_RMENU, 0x00000000u, 0xffeau},
    {VK_OEM_AUTO, 0x00000000u, 0xff2au},   {VK_OEM_ENLW, 0x00000000u, 0xff2au},
    {VK_RETURN, 0x00000000u, 0xff0du},     {VK_RETURN, 0x01000000u, 0xff8du},
    {VK_SHIFT, 0x00000000u, 0xffe1u},      {VK_SHIFT, 0x00360000u, 0xffe2u},
    {VK_CONTROL, 0x00000000u, 0xffe3u},    {VK_CONTROL, 0x01000000u, 0xffe4u},
});

TEST(KeyTranslationContract, MappedKeysAndEveryModifierCombination) {
  for (const auto& entry : mapped_keys) {
    for (std::uint32_t bits = 0; bits < 32; ++bits) {
      std::array<BYTE, 256> state{};
      state[VK_SHIFT] = bits & 1u ? 0x80 : 0;
      state[VK_CAPITAL] = bits & 2u ? 1 : 0;
      state[VK_CONTROL] = bits & 4u ? 0x80 : 0;
      state[VK_MENU] = bits & 8u ? 0x80 : 0;
      const auto message = entry.message | (bits & 16u ? 0x80000000u : 0u);
      auto expected_mask = (bits & 15u) | (bits & 16u ? 0x4000u : 0u);
      if (entry.virtual_key == VK_CAPITAL && !(bits & 16u))
        expected_mask ^= 2u;

      weasel::key_event result;
      SCOPED_TRACE(entry.virtual_key);
      SCOPED_TRACE(bits);
      ASSERT_TRUE(weasel::convert_key_event(
          entry.virtual_key,
          weasel::win32_key_message(static_cast<LPARAM>(message)), state,
          result));
      EXPECT_EQ(result.packed(), (expected_mask << 16) | entry.keysym);
    }
  }
}
}  // namespace
