#include <windows.h>

import std;
import weasel.text;
import weasel.process;

namespace {
void Check(bool condition, std::string_view message) {
  if (!condition) {
    std::cerr << message << '\n';
    std::exit(1);
  }
}
}  // namespace

int main() {
  using namespace weasel;
  // Preserve UTF-16 offsets for supplementary-plane characters and the
  // historical truncation at embedded NULs.
  const std::string utf8 =
      "\xE5\xB0\x8F\xE7\x8B\xBC\xE6\xAF\xAB\xF0\x9F\x98\x80";
  const std::wstring wide = L"\u5c0f\u72fc\u6beb\U0001f600";
  Check(u8tow(utf8) == wide, "UTF-8 to UTF-16");
  Check(wtou8(wide) == utf8, "UTF-16 to UTF-8");
  Check(utf8towcslen(utf8.data(), static_cast<int>(utf8.size())) == 5,
        "UTF-16 code unit count");
  Check(u8tow(std::string("a\0b", 3)) == L"a", "legacy embedded NUL");
  Check(wtou8(std::wstring(L"a\0b", 3)) == "a", "legacy embedded wide NUL");
  Check(u8tow("").empty() && wtou8(L"").empty(), "empty text");
  Check(u8tow("\xff") == L"\ufffd", "invalid UTF-8 replacement");
  Check(escape_string(std::string("a\\b\n\t")) == "a\\\\b\\n\\t",
        "narrow escaping");
  Check(unescape_string(std::string("a\\\\b\\n\\t")) == "a\\b\n\t",
        "narrow unescaping");
  Check(escape_string(wide + L"\\\n\t") == wide + L"\\\\\\n\\t",
        "wide escaping");
  Check(unescape_string(wide + L"\\\\\\n\\t") == wide + L"\\\n\t",
        "wide unescaping");
  Check(unescape_string(std::wstring(L"a\\q\\")) == L"aq",
        "legacy unknown escape");
  std::vector<std::wstring> pieces;
  split(pieces, L",x,,", L",");
  Check(pieces == std::vector<std::wstring>{L"", L"x", L"", L""},
        "split empties");
  split(pieces, L"", L",");
  Check(pieces == std::vector<std::wstring>{L""}, "split empty string");
  std::wstring lower = L"WeAsEl.ExE";
  to_lower(lower);
  Check(lower == L"weasel.exe", "lowercase client name");
  wchar_t user[257]{};
  DWORD count = 257;
  Check(GetUserNameW(user, &count) && get_username() == user, "username");
  Check(!LaunchLocalProgram({}, L"unused.exe"), "reject empty executable root");
  Check(!StartLocalProgram(L"relative", L"unused.exe"), "reject relative root");
  std::cout << "Common text and process module tests passed\n";
}
