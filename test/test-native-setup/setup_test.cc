#include "setup.h"
#include "setup_profile.h"
#include <array>
#include <gtest/gtest.h>

namespace {

struct expected_profile {
  LANGID language;
  const wchar_t* name;
};

class SetupProfile : public testing::TestWithParam<expected_profile> {};

TEST_P(SetupProfile, PreservesRegisteredLanguageMapping) {
  const auto [language, name] = GetParam();
  EXPECT_STREQ(weasel::setup::profile_name(language), name);
}

INSTANTIATE_TEST_SUITE_P(AllSupportedLanguages,
                         SetupProfile,
                         testing::Values(expected_profile{0x0804, L"hans"},
                                         expected_profile{0x0404, L"hant"},
                                         expected_profile{0x0c04, L"hongkong"},
                                         expected_profile{0x1404, L"macau"},
                                         expected_profile{0x1004,
                                                          L"singapore"}));

TEST(NativeSetup, RejectsUnsupportedLanguageBeforeTouchingSystem) {
  constexpr LANGID unknown{0x0409};
  EXPECT_EQ(weasel::setup::profile_name(unknown), nullptr);
  EXPECT_EQ(weasel::native_setup::register_profile(unknown, true, false), 1);
  EXPECT_EQ(weasel::native_setup::register_profile(unknown, false, true), 1);
}

TEST(NativeSetup, RejectsMissingPortableRootBeforeContactingShell) {
  EXPECT_EQ(weasel::native_setup::start_desktop_server({}), E_INVALIDARG);
  constexpr std::array<std::uint16_t, 4> nul_path{'C', ':', 0, 'x'};
  EXPECT_EQ(weasel::native_setup::start_desktop_server(
                {nul_path.data(), nul_path.size()}),
            E_INVALIDARG);
}

}  // namespace
