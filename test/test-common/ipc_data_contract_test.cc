#include <gtest/gtest.h>
#include <WeaselIPCData.h>
#include <KeyEvent.h>
#include <cstdint>
#include <type_traits>

namespace {
using namespace weasel;

TEST(IpcDataContract, TextAndContextEmptySemantics) {
  TextRange range;
  EXPECT_EQ(range.start, 0);
  EXPECT_EQ(range.end, 0);
  EXPECT_EQ(range.cursor, -1);
  TextAttribute attr;
  EXPECT_EQ(attr.type, NONE);
  Text text;
  text.attributes.push_back(attr);
  EXPECT_TRUE(text.empty());
  EXPECT_NE(text, Text{});
  text.clear();
  EXPECT_EQ(text, Text{});
  Context context;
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
  EXPECT_EQ(context, Context{});
}

TEST(IpcDataContract, CandidateEqualityAndReset) {
  CandidateInfo original;
  EXPECT_EQ(original.currentPage, 0);
  EXPECT_EQ(original.totalPages, 0);
  EXPECT_EQ(original.highlighted, 0);
  EXPECT_FALSE(original.is_last_page);
  original.candies.emplace_back(L"candidate");
  original.comments.emplace_back(L"comment");
  original.labels.emplace_back(L"1");
  original.candies.front().attributes.emplace_back(0, 1, HIGHLIGHTED);
  const auto check = [&](auto change) {
    auto changed = original;
    change(changed);
    EXPECT_FALSE(changed == original);
    EXPECT_TRUE(changed != original);
    EXPECT_EQ(changed == original, original == changed);
    changed.clear();
    EXPECT_EQ(changed, CandidateInfo{});
  };
  check([](auto& v) { ++v.currentPage; });
  check([](auto& v) { ++v.totalPages; });
  check([](auto& v) { ++v.highlighted; });
  check([](auto& v) { v.is_last_page = true; });
  check([](auto& v) { v.candies.clear(); });
  check([](auto& v) { v.comments.clear(); });
  check([](auto& v) { v.labels.clear(); });
  check([](auto& v) { v.candies.front().str += L"x"; });
  check([](auto& v) { ++v.candies.front().attributes.front().range.cursor; });
  check([](auto& v) { v.candies.front().attributes.front().type = NONE; });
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
  const UIStyle original;
  auto changed = original;
#define ARCHIVE_FIELD(name)                             \
  if (std::string_view(#name) == "label_text_format") { \
  } else {                                              \
    check_default(original.name);                       \
  }                                                     \
  changed = original;                                   \
  change_field(changed.name);                           \
  EXPECT_NE(changed, original) << #name;
#include <weasel_style_archive_fields.inc>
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
  EXPECT_EQ(static_cast<std::uint32_t>(UIStyle::FORCE_DWORD), 0xffffffffu);
  EXPECT_EQ(static_cast<std::int32_t>(UIStyle::FORCE_DWORD), -1);
}

TEST(IpcDataContract, StatusAndConfigReset) {
  Status status;
  EXPECT_TRUE(status.schema_name.empty());
  EXPECT_TRUE(status.schema_id.empty());
  EXPECT_FALSE(status.ascii_mode);
  EXPECT_FALSE(status.composing);
  EXPECT_FALSE(status.disabled);
  EXPECT_FALSE(status.full_shape);
  EXPECT_EQ(status.type, SCHEMA);
  status.schema_name = L"schema";
  status.schema_id = L"id";
  status.ascii_mode = status.composing = status.disabled = status.full_shape =
      true;
  status.type = FULL_SHAPE;
  EXPECT_FALSE(status == Status{});
  status.reset();
  EXPECT_EQ(status, Status{});
  Config config;
  EXPECT_FALSE(config.inline_preedit);
  EXPECT_FALSE(config.discard_preedit_on_external_termination);
  config.inline_preedit = config.discard_preedit_on_external_termination = true;
  config.reset();
  EXPECT_FALSE(config.inline_preedit);
  EXPECT_FALSE(config.discard_preedit_on_external_termination);
}

TEST(IpcDataContract, KeyWirePacking) {
  static_assert(sizeof(KeyInfo) == sizeof(std::uint32_t));
  static_assert(sizeof(KeyEvent) == sizeof(std::uint32_t));
  for (const auto packed : {0u, 0xffffffffu, 0x81ab1234u, 0x4000ff00u}) {
    KeyInfo info(static_cast<LPARAM>(packed));
    EXPECT_EQ(info.repeatCount, packed & 0xffffu);
    EXPECT_EQ(info.scanCode, (packed >> 16) & 0xffu);
    EXPECT_EQ(info.isExtended, (packed >> 24) & 1u);
    EXPECT_EQ(info.reserved, (packed >> 25) & 0xfu);
    EXPECT_EQ(info.contextCode, (packed >> 29) & 1u);
    EXPECT_EQ(info.prevKeyState, (packed >> 30) & 1u);
    EXPECT_EQ(info.isKeyUp, (packed >> 31) & 1u);
    EXPECT_EQ(static_cast<UINT32>(info), packed);
    const KeyEvent event(packed);
    EXPECT_EQ(event.keycode, packed & 0xffffu);
    EXPECT_EQ(event.mask, packed >> 16);
    EXPECT_EQ(static_cast<UINT32>(event), packed);
  }
  EXPECT_EQ(static_cast<UINT32>(KeyEvent(0x12345678u, 0xabcd9876u)),
            0x98765678u);
}
}  // namespace
