#include <windows.h>
#include <objbase.h>
#include <gtest/gtest.h>
#include <wil/resource.h>

import std;
import weasel.system;
import weasel.log;

namespace {
static_assert(!std::is_copy_constructible_v<weasel::debug_stream>);
static_assert(!std::is_copy_assignable_v<weasel::debug_stream>);
static_assert(!std::is_move_constructible_v<weasel::debug_stream>);
static_assert(!std::is_move_assignable_v<weasel::debug_stream>);

TEST(System, ReadsRegistryStringsWithoutTruncation) {
  GUID id{};
  ASSERT_EQ(CoCreateGuid(&id), S_OK);
  wchar_t guid[40]{};
  ASSERT_NE(StringFromGUID2(id, guid, std::size(guid)), 0);
  const auto path = std::wstring(L"Software\\WeaselUtilityTest-") + guid;
  wil::unique_hkey key;
  ASSERT_EQ(RegCreateKeyExW(HKEY_CURRENT_USER, path.c_str(), 0, nullptr,
                            REG_OPTION_VOLATILE, KEY_READ | KEY_WRITE, nullptr,
                            key.put(), nullptr),
            ERROR_SUCCESS);
  const auto cleanup = wil::scope_exit([&] {
    key.reset();
    RegDeleteKeyW(HKEY_CURRENT_USER, path.c_str());
  });
  const std::wstring long_value(700, L'中');
  const std::wstring short_value = L"测试字符串";
  for (const auto& input : {short_value, long_value, std::wstring{}}) {
    ASSERT_EQ(RegSetValueExW(
                  key.get(), L"Value", 0, REG_SZ,
                  reinterpret_cast<const BYTE*>(input.c_str()),
                  static_cast<DWORD>((input.size() + 1) * sizeof(wchar_t))),
              ERROR_SUCCESS);
    std::wstring actual = L"unchanged";
    EXPECT_EQ(
        weasel::read_registry_string(key.get(), nullptr, L"Value", actual),
        ERROR_SUCCESS);
    EXPECT_EQ(actual, input);
  }
  std::wstring unchanged = L"unchanged";
  EXPECT_EQ(
      weasel::read_registry_string(key.get(), nullptr, L"Missing", unchanged),
      ERROR_FILE_NOT_FOUND);
  EXPECT_EQ(unchanged, L"unchanged");
}

TEST(System, SharedDataIsAdjacentToExecutable) {
  wchar_t executable[32768]{};
  const DWORD count =
      GetModuleFileNameW(nullptr, executable, std::size(executable));
  ASSERT_GT(count, 0u);
  ASSERT_LT(count, std::size(executable));
  EXPECT_EQ(weasel::shared_data_path(),
            std::filesystem::path(executable).parent_path() / L"data");
  EXPECT_TRUE(
      weasel::read_executable_resource("missing-test-resource", "APPCAST")
          .empty());
}

TEST(Log, PreservesStrictHresultContract) {
  EXPECT_EQ(weasel::hresult_to_string(S_OK), "Success");
  EXPECT_FALSE(weasel::hresult_to_string(E_FAIL).empty());
  EXPECT_NO_THROW(weasel::check_hresult(S_OK));
  EXPECT_THROW(weasel::check_hresult(S_FALSE), weasel::com_error);
  try {
    weasel::check_hresult(E_FAIL);
    FAIL() << "expected com_error";
  } catch (const weasel::com_error& error) {
    EXPECT_EQ(error.result, E_FAIL);
  }
}

TEST(Log, LevelClampsNegativeValuesAndRestoresPriorState) {
  const int old = weasel::get_log_level();
  const auto restore = wil::scope_exit([&] { weasel::set_log_level(old); });
  weasel::set_log_level(-1);
  EXPECT_EQ(weasel::get_log_level(), 0);
  weasel::log(weasel::log_level::info) << "disabled";
  weasel::set_log_level(2);
  EXPECT_EQ(weasel::get_log_level(), 2);
}
}  // namespace
