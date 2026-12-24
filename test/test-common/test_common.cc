#include <windows.h>
#include <gtest/gtest.h>

import std;
import weasel.text;
import weasel.process;

namespace {
using namespace weasel;

TEST(Text, Utf8Roundtrip) {
  // Supplementary-plane characters occupy two UTF-16 code units.
  const std::string utf8 =
      "\xE5\xB0\x8F\xE7\x8B\xBC\xE6\xAF\xAB\xF0\x9F\x98\x80";
  const std::wstring wide = L"\u5c0f\u72fc\u6beb\U0001f600";
  EXPECT_EQ(u8tow(utf8), wide);
  EXPECT_EQ(wtou8(wide), utf8);
  EXPECT_EQ(utf8towcslen(utf8.data(), static_cast<int>(utf8.size())), 5);
}

TEST(Text, LegacyConversion) {
  EXPECT_EQ(u8tow(std::string("a\0b", 3)), L"a");
  EXPECT_EQ(wtou8(std::wstring(L"a\0b", 3)), "a");
  EXPECT_TRUE(u8tow("").empty());
  EXPECT_TRUE(wtou8(L"").empty());
  EXPECT_EQ(u8tow("\xff"), L"\ufffd");
}

TEST(Text, EscapeNarrow) {
  EXPECT_EQ(escape_string(std::string("a\\b\n\t")), "a\\\\b\\n\\t");
  EXPECT_EQ(unescape_string(std::string("a\\\\b\\n\\t")), "a\\b\n\t");
}

TEST(Text, EscapeWide) {
  const std::wstring wide = L"\u5c0f\u72fc\u6beb\U0001f600";
  EXPECT_EQ(escape_string(wide + L"\\\n\t"), wide + L"\\\\\\n\\t");
  EXPECT_EQ(unescape_string(wide + L"\\\\\\n\\t"), wide + L"\\\n\t");
  EXPECT_EQ(unescape_string(std::wstring(L"a\\q\\")), L"aq");
}

TEST(Text, SplitPreservesEmptyFields) {
  std::vector<std::wstring> pieces;
  split(pieces, L",x,,", L",");
  EXPECT_EQ(pieces, (std::vector<std::wstring>{L"", L"x", L"", L""}));
  split(pieces, L"", L",");
  EXPECT_EQ(pieces, std::vector<std::wstring>{L""});
  split(pieces, L"a:b,c", L":,");
  EXPECT_EQ(pieces, (std::vector<std::wstring>{L"a", L"b", L"c"}));
  split(pieces, L"x,y", L"");
  EXPECT_EQ(pieces, std::vector<std::wstring>{L"x,y"});
  split(pieces, L",", L",");
  EXPECT_EQ(pieces, (std::vector<std::wstring>{L"", L""}));
}

TEST(Text, LowercaseClientName) {
  std::wstring lower = L"WeAsEl.ExE";
  to_lower(lower);
  EXPECT_EQ(lower, L"weasel.exe");
}

TEST(Process, CurrentUsername) {
  wchar_t user[257]{};
  DWORD count = 257;
  ASSERT_TRUE(GetUserNameW(user, &count));
  EXPECT_EQ(get_username(), user);
}

TEST(Process, RejectInvalidExecutableRoot) {
  EXPECT_FALSE(launch_local_program({}, L"unused.exe"));
  EXPECT_EQ(start_local_program(L"relative", L"unused.exe"), nullptr);
}
}  // namespace
