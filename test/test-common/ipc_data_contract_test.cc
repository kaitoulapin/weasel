#include <gtest/gtest.h>
#include <ipc/model.h>
#include <ipc/key_event.h>
#include <windows.h>
#include <cstdint>
#include <type_traits>

import weasel.tsf.key_translation;

namespace {
using namespace weasel;

TEST(IpcDataContract, TextAndContextEmptySemantics) {
  text_range range;
  EXPECT_EQ(range.start, 0);
  EXPECT_EQ(range.end, 0);
  EXPECT_EQ(range.cursor, -1);
  text_attribute attr;
  EXPECT_EQ(attr.type, text_attribute_type::none);
  ipc_text text;
  text.attributes.push_back(attr);
  EXPECT_TRUE(text.empty());
  EXPECT_NE(text, ipc_text{});
  text.clear();
  EXPECT_EQ(text, ipc_text{});
  ipc_context context;
  context.cinfo.labels.emplace_back(L"1");
  // empty() means no candidate or composition; operator! also considers labels
  // and comments. Preserve this historical distinction.
  EXPECT_TRUE(context.empty());
  EXPECT_FALSE(!context);
  context.clear();
  EXPECT_TRUE(!context);
  context.cinfo.comments.emplace_back(L"comment");
  EXPECT_TRUE(context.empty());
  EXPECT_FALSE(!context);
  context.clear();
  EXPECT_EQ(context, ipc_context{});
}

TEST(IpcDataContract, CandidateEqualityAndReset) {
  candidate_info original;
  EXPECT_EQ(original.current_page, 0);
  EXPECT_EQ(original.total_pages, 0);
  EXPECT_EQ(original.highlighted, 0);
  EXPECT_FALSE(original.is_last_page);
  original.candies.emplace_back(L"candidate");
  original.comments.emplace_back(L"comment");
  original.labels.emplace_back(L"1");
  original.candies.front().attributes.emplace_back(
      0, 1, text_attribute_type::highlighted);
  const auto check = [&](auto change) {
    auto changed = original;
    change(changed);
    EXPECT_FALSE(changed == original);
    EXPECT_TRUE(changed != original);
    EXPECT_EQ(changed == original, original == changed);
    changed.clear();
    EXPECT_EQ(changed, candidate_info{});
  };
  check([](auto& v) { ++v.current_page; });
  check([](auto& v) { ++v.total_pages; });
  check([](auto& v) { ++v.highlighted; });
  check([](auto& v) { v.is_last_page = true; });
  check([](auto& v) { v.candies.clear(); });
  check([](auto& v) { v.comments.clear(); });
  check([](auto& v) { v.labels.clear(); });
  check([](auto& v) { v.candies.front().str += L"x"; });
  check([](auto& v) { ++v.candies.front().attributes.front().range.cursor; });
  check([](auto& v) {
    v.candies.front().attributes.front().type = text_attribute_type::none;
  });
}

template <typename T>
void check_default(const T& value) {
  if constexpr (std::is_same_v<T, std::wstring>)
    EXPECT_TRUE(value.empty());
  else
    EXPECT_EQ(value, T{});
}

template <typename T>
void change_field(T& value) {
  if constexpr (std::is_same_v<T, std::wstring>)
    value += L"x";
  else if constexpr (std::is_enum_v<T>)
    value = static_cast<T>(1);
  else if constexpr (std::is_same_v<T, bool>)
    value = !value;
  else
    ++value;
}

TEST(IpcDataContract, StyleDefaultsAndEachFieldComparison) {
  const ui_style original;
  auto changed = original;
#define ARCHIVE_FIELD(name)                             \
  if (std::string_view(#name) == "label_text_format") { \
  } else {                                              \
    check_default(original.name);                       \
  }                                                     \
  changed = original;                                   \
  change_field(changed.name);                           \
  EXPECT_NE(changed, original) << #name;
#include "../../weasel-rs/weasel-core/archive-fields.inc"
#undef ARCHIVE_FIELD
  EXPECT_EQ(original.label_text_format, L"%s.");
  EXPECT_FALSE(original.reserve_mark_space);
  EXPECT_EQ(original.independent_render_mode, 0);
  changed = original;
  changed.reserve_mark_space = true;
  EXPECT_NE(changed, original);
  changed = original;
  changed.independent_render_mode = 1;
  EXPECT_NE(changed, original);
  EXPECT_FALSE(original != original);
  EXPECT_EQ(static_cast<std::uint32_t>(ui_style::anti_alias_mode::force_dword),
            0xffffffffu);
  EXPECT_EQ(static_cast<std::int32_t>(ui_style::anti_alias_mode::force_dword),
            -1);
}

TEST(IpcDataContract, StatusAndConfigReset) {
  ipc_status status;
  EXPECT_TRUE(status.schema_name.empty());
  EXPECT_TRUE(status.schema_id.empty());
  EXPECT_FALSE(status.ascii_mode);
  EXPECT_FALSE(status.composing);
  EXPECT_FALSE(status.disabled);
  EXPECT_FALSE(status.full_shape);
  EXPECT_EQ(status.type, icon_type::schema);
  status.schema_name = L"schema";
  status.schema_id = L"id";
  status.ascii_mode = status.composing = status.disabled = status.full_shape =
      true;
  status.type = icon_type::full_shape;
  EXPECT_FALSE(status == ipc_status{});
  status.reset();
  EXPECT_EQ(status, ipc_status{});
  ipc_config config;
  EXPECT_FALSE(config.inline_preedit);
  EXPECT_FALSE(config.discard_preedit_on_external_termination);
  config.inline_preedit = config.discard_preedit_on_external_termination = true;
  config.reset();
  EXPECT_FALSE(config.inline_preedit);
  EXPECT_FALSE(config.discard_preedit_on_external_termination);
}

TEST(IpcDataContract, KeyWirePacking) {
  static_assert(sizeof(win32_key_message) == sizeof(std::uint32_t));
  static_assert(sizeof(key_event) == sizeof(std::uint32_t));
  for (const auto packed : {0u, 0xffffffffu, 0x81ab1234u, 0x4000ff00u}) {
    win32_key_message info(static_cast<LPARAM>(packed));
    EXPECT_EQ(info.repeat_count(), packed & 0xffffu);
    EXPECT_EQ(info.scan_code(), (packed >> 16) & 0xffu);
    EXPECT_EQ(info.is_extended(), (packed >> 24) & 1u);
    EXPECT_EQ(info.reserved(), (packed >> 25) & 0xfu);
    EXPECT_EQ(info.context_code(), (packed >> 29) & 1u);
    EXPECT_EQ(info.previous_key_state(), (packed >> 30) & 1u);
    EXPECT_EQ(info.is_key_up(), (packed >> 31) & 1u);
    EXPECT_EQ(info.packed(), packed);
    const key_event event(packed);
    EXPECT_EQ(event.keycode, packed & 0xffffu);
    EXPECT_EQ(event.mask, packed >> 16);
    EXPECT_EQ(event.packed(), packed);
  }
  // Exercise every 16-bit keycode and modifier word without depending on
  // the current keyboard layout or the host's key state.
  for (std::uint32_t value = 0; value <= 0xffffu; ++value) {
    const auto packed = (value << 16) | (0xffffu - value);
    const key_event event(packed);
    EXPECT_EQ(event.mask, value);
    EXPECT_EQ(event.keycode, 0xffffu - value);
    EXPECT_EQ(event.packed(), packed);
  }
  EXPECT_EQ(key_event(0x12345678u, 0xabcd9876u).packed(), 0x98765678u);
}
}  // namespace
