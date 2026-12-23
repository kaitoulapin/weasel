#pragma once

#include <windows.h>
#include <algorithm>
#include <array>

namespace weasel::setup {
struct profile {
  LANGID language;
  const wchar_t* name;
};

inline constexpr std::array profiles{
    profile{0x0804, L"hans"},      profile{0x0404, L"hant"},
    profile{0x0c04, L"hongkong"},  profile{0x1404, L"macau"},
    profile{0x1004, L"singapore"},
};

[[nodiscard]] constexpr const wchar_t* profile_name(LANGID language) noexcept {
  const auto match = std::ranges::find(profiles, language, &profile::language);
  return match == profiles.end() ? nullptr : match->name;
}
}  // namespace weasel::setup
