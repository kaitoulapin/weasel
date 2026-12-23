#include <windows.h>
#include <resource.h>
#include <gtest/gtest.h>
#include <wil/resource.h>
#include <WeaselIPC.h>
#include <WeaselIPCData.h>

import std;
import weasel.process;
import weasel.config_menu;
import weasel.localization;

namespace {

static_assert(sizeof(weasel::PipeMessage) == 12);
static_assert(WEASEL_IPC_START_MAINTENANCE == 0x8009);
static_assert(WEASEL_IPC_END_MAINTENANCE == 0x800a);

// Shared catalog indices are independent of C++ enumerator spelling.
static_assert(static_cast<std::uint32_t>(weasel::native_message::settings) ==
              0);
static_assert(
    static_cast<std::uint32_t>(weasel::native_message::lang_bar_label) == 17);
static_assert(
    static_cast<std::uint32_t>(weasel::native_message::deploy_failure) == 24);

// Exercise the same registry reader used by TSF and the update server.
struct LanguageFixture {
  std::wstring name = L"Software\\WeaselNativeLanguageTest-" +
                      std::to_wstring(GetCurrentProcessId()) + L"-" +
                      std::to_wstring(GetTickCount64());
  HKEY root = nullptr;
  HKEY preferences = nullptr;
  LanguageFixture() {
    DWORD disposition = 0;
    if (!(RegCreateKeyExW(HKEY_CURRENT_USER, name.c_str(), 0, nullptr,
                          REG_OPTION_VOLATILE, KEY_ALL_ACCESS, nullptr, &root,
                          &disposition) == ERROR_SUCCESS &&
          disposition == REG_CREATED_NEW_KEY))
      throw std::runtime_error("could not create isolated language fixture");
    if (!(RegCreateKeyExW(root, L"Software\\Rime\\Weasel", 0, nullptr,
                          REG_OPTION_VOLATILE, KEY_ALL_ACCESS, nullptr,
                          &preferences, nullptr) == ERROR_SUCCESS))
      throw std::runtime_error("could not create fixture preference key");
  }
  ~LanguageFixture() {
    if (preferences)
      RegCloseKey(preferences);
    if (root)
      RegCloseKey(root);
    RegDeleteTreeW(HKEY_CURRENT_USER, name.c_str());
  }
  void Set(const wchar_t* code) {
    ASSERT_TRUE(RegSetValueExW(
                    preferences, L"Language", 0, REG_SZ,
                    reinterpret_cast<const BYTE*>(code),
                    static_cast<DWORD>((wcslen(code) + 1) * sizeof(wchar_t))) ==
                ERROR_SUCCESS)
        << "could not save isolated language choice";
  }
};

void CheckRegistryLanguages() {
  LanguageFixture fixture;
  for (const auto& entry :
       std::array<std::pair<const wchar_t*, LANGID>, 5>{{{L"eng", 0x0409},
                                                         {L"chs", 0x0804},
                                                         {L"cht", 0x0404},
                                                         {L"jpn", 0x0411},
                                                         {L"kor", 0x0412}}}) {
    fixture.Set(entry.first);
    ASSERT_TRUE(weasel::native_ui_language(fixture.root) == entry.second)
        << "native registry language resolution failed";
  }
  ASSERT_TRUE(RegDeleteValueW(fixture.preferences, L"Language") ==
              ERROR_SUCCESS)
      << "could not reset fixture preference";
  ASSERT_TRUE(
      weasel::native_ui_language(fixture.root) ==
      weasel::resolve_native_language(nullptr, GetUserDefaultUILanguage()))
      << "native system language fallback failed";
}

void CheckMenu(HMENU menu,
               const std::filesystem::path& missing_root,
               LANGID language,
               bool tsf) {
  const auto destroy = wil::scope_exit([&] {
    if (menu)
      DestroyMenu(menu);
  });
  ASSERT_NE(menu, nullptr) << "missing menu";
  HMENU popup = GetSubMenu(menu, 0);
  ASSERT_TRUE(popup != nullptr) << "missing menu popup";
  for (size_t i = 0; i < weasel::config_menu_commands.size(); ++i) {
    ASSERT_TRUE(GetMenuItemID(popup, static_cast<int>(i)) ==
                weasel::config_menu_commands[i])
        << "configuration entries must be first, in page order";
  }
  weasel::localize_native_menu(popup, language, tsf);
  for (int pos = 0; pos < GetMenuItemCount(popup); ++pos) {
    const auto id = GetMenuItemID(popup, pos);
    if (id == UINT(-1) || id == 0)
      continue;
    const auto* expected = weasel::native_menu_text(language, id, tsf);
    wchar_t actual[128]{};
    ASSERT_TRUE(expected &&
                GetMenuStringW(popup, pos, actual, _countof(actual),
                               MF_BYPOSITION) > 0 &&
                wcscmp(actual, expected) == 0)
        << "native menu text did not match its Fluent catalog";
  }
  weasel::prune_config_menu(popup, missing_root);
  for (const auto id : weasel::config_menu_commands) {
    ASSERT_TRUE(GetMenuState(popup, id, MF_BYCOMMAND) == UINT(-1))
        << "unavailable GPUI page shortcut was not removed";
  }
}

void CheckResource(const std::filesystem::path& binary,
                   UINT id,
                   WORD language,
                   bool tsf,
                   const std::filesystem::path& missing_root) {
  HMODULE module =
      LoadLibraryExW(binary.c_str(), nullptr,
                     LOAD_LIBRARY_AS_DATAFILE | LOAD_LIBRARY_AS_IMAGE_RESOURCE);
  const auto unload = wil::scope_exit([&] {
    if (module)
      FreeLibrary(module);
  });
  ASSERT_NE(module, nullptr)
      << "could not load compiled binary resources: " << binary
      << ", Win32 error " << GetLastError();
  HRSRC resource = FindResourceW(module, MAKEINTRESOURCEW(id), RT_MENU);
  ASSERT_TRUE(resource != nullptr) << "could not find compiled menu";
  HGLOBAL data = LoadResource(module, resource);
  ASSERT_TRUE(data != nullptr) << "could not load menu resource";
  CheckMenu(
      LoadMenuIndirectW(static_cast<const MENUTEMPLATEW*>(LockResource(data))),
      missing_root, language, tsf);
}

struct TemporaryRoot {
  std::filesystem::path path =
      std::filesystem::temp_directory_path() /
      (L"weasel config menu-" + std::to_wstring(GetCurrentProcessId()) + L"-" +
       std::to_wstring(GetTickCount64()));
  TemporaryRoot() {
    if (!(std::filesystem::create_directory(path)))
      throw std::runtime_error("temporary root exists");
  }
  ~TemporaryRoot() {
    std::error_code error;
    std::filesystem::remove(weasel::config_ui_path(path), error);
    std::filesystem::remove(path / L"weasel-config.exe", error);
    std::filesystem::remove(path / L"WeaselServer.exe", error);
    std::filesystem::remove(path / L"server.received", error);
    std::filesystem::remove(path / L"deploy.received", error);
    std::filesystem::remove(path / L"sync.received", error);
    std::filesystem::remove(path, error);
  }
};

void CheckMaintenanceRoutes(const std::filesystem::path& root,
                            const std::filesystem::path& self) {
  ASSERT_TRUE(!weasel::launch_config_maintenance(
      root, weasel::config_maintenance::deploy))
      << "missing CLI should fail to launch";
  // Run this test executable as a stand-in for the packaged CLI. Verify the
  // child gets exactly one verb and the expected working directory, with
  // no live server or user dictionaries touched.
  std::filesystem::copy_file(self, root / L"weasel-config.exe");
  for (const auto action :
       {weasel::config_maintenance::deploy, weasel::config_maintenance::sync}) {
    std::unique_ptr<void, decltype(&CloseHandle)> process(
        weasel::start_config_maintenance(root, action), CloseHandle);
    ASSERT_TRUE(process != nullptr) << "failed to launch CLI fixture";
    ASSERT_TRUE(WaitForSingleObject(process.get(), 10000) == WAIT_OBJECT_0)
        << "CLI fixture did not exit";
    DWORD code = 1;
    ASSERT_TRUE(GetExitCodeProcess(process.get(), &code) && code == 0)
        << "CLI fixture exited unsuccessfully";
    ASSERT_TRUE(std::filesystem::exists(
        root / (action == weasel::config_maintenance::deploy
                    ? L"deploy.received"
                    : L"sync.received")))
        << "CLI fixture received wrong command or working directory";
  }
}

void CheckServerLaunch(const std::filesystem::path& root,
                       const std::filesystem::path& self) {
  ASSERT_TRUE(!weasel::launch_local_program(root, L"WeaselServer.exe"))
      << "missing server should not launch";
  ASSERT_TRUE(!weasel::launch_local_program({}, L"WeaselServer.exe"))
      << "an empty install directory should not launch a server";
  // The fixture path contains spaces. It writes the marker only when invoked
  // with no extra arguments; the marker must appear in the install directory.
  std::filesystem::copy_file(self, root / L"WeaselServer.exe");
  std::unique_ptr<void, decltype(&CloseHandle)> process(
      weasel::start_local_program(root, L"WeaselServer.exe"), CloseHandle);
  ASSERT_TRUE(process != nullptr) << "failed to launch server fixture";
  ASSERT_TRUE(WaitForSingleObject(process.get(), 10000) == WAIT_OBJECT_0)
      << "server fixture did not exit";
  DWORD code = 1;
  ASSERT_TRUE(GetExitCodeProcess(process.get(), &code) && code == 0)
      << "server fixture exited unsuccessfully";
  ASSERT_TRUE(std::filesystem::exists(root / L"server.received"))
      << "server fixture received wrong arguments or working directory";
}

void CheckLaunchRoutes(const std::filesystem::path& root) {
  for (const auto id : weasel::config_menu_commands)
    ASSERT_TRUE(!weasel::resolve_config_menu_command(root, id))
        << "configuration entry must be unavailable without GPUI";
  std::ofstream(weasel::config_ui_path(root)) << "fixture, never executed";
  const std::array<const wchar_t*, 4> arguments{
      L"", L"--page schemes", L"--page themes", L"--page dictionaries"};
  for (size_t i = 0; i < weasel::config_menu_commands.size(); ++i) {
    const auto launch = weasel::resolve_config_menu_command(
        root, weasel::config_menu_commands[i]);
    ASSERT_TRUE(launch && launch->executable == weasel::config_ui_path(root) &&
                launch->arguments == arguments[i])
        << "incorrect GPUI launch route";
  }
  HMENU popup = CreatePopupMenu();
  ASSERT_NE(popup, nullptr);
  const auto destroy = wil::scope_exit([&] { DestroyMenu(popup); });
  for (const auto id : weasel::config_menu_commands)
    AppendMenuW(popup, MF_STRING, id, L"fixture");
  weasel::prune_config_menu(popup, root);
  ASSERT_TRUE(GetMenuItemCount(popup) == 4)
      << "available GPUI links were removed";
}

std::filesystem::path serverBinary, tsfBinary, selfBinary;

TEST(ConfigMenu, RegistryLanguages) {
  CheckRegistryLanguages();
}

TEST(ConfigMenu, LocalizedResources) {
  TemporaryRoot root;
  for (const auto language : {0x0804, 0x0404, 0x0409, 0x0411, 0x0412}) {
    SCOPED_TRACE(language);
    CheckResource(serverBinary, IDR_MENU_POPUP, language, false, root.path);
    CheckResource(tsfBinary, IDR_MENU_POPUP, language, true, root.path);
  }
}

TEST(ConfigMenu, CatalogStrings) {
  using weasel::native_message;
  ASSERT_TRUE(
      wcscmp(weasel::native_text(0x0409, native_message::lang_bar_tooltip),
             L"Left-click to switch modes\n\nRight-click for more options") ==
      0)
      << "tooltip changed";
  ASSERT_TRUE(
      wcscmp(weasel::native_text(0x0804, native_message::program_folder),
             L"程序文件夹(&P)") == 0)
      << "original tray label changed";
  ASSERT_TRUE(
      wcscmp(weasel::native_text(0x0804, native_message::program_folder_tsf),
             L"程序文件夹 (&P)") == 0)
      << "original TSF label changed";
  ASSERT_TRUE(weasel::resolve_native_language(L"jpn", 0x0409) == 0x0411 &&
              weasel::resolve_native_language(L"kor", 0x0409) == 0x0412)
      << "language overrides failed";
}

TEST(ConfigMenu, NativeLookupPerformance) {
  using weasel::native_message;
  // Include FFI dispatch in the measurement; cached UI strings do not call
  // it.
  constexpr int iterations = 1000000;
  volatile size_t total = 0;
  auto start = std::chrono::steady_clock::now();
  for (int i = 0; i < iterations; ++i) {
    const auto* value = weasel::native_text(0x0409, native_message::settings);
    total = total + value[0];
  }
  auto elapsed = std::chrono::duration<double, std::nano>(
                     std::chrono::steady_clock::now() - start)
                     .count();
  std::cout << "Native lookup: " << elapsed / iterations
            << " ns/call, checksum " << total << "\n";
}

TEST(ConfigMenu, GuiRoutes) {
  TemporaryRoot root;
  CheckLaunchRoutes(root.path);
}

TEST(ConfigMenu, MaintenanceRoutes) {
  TemporaryRoot root;
  CheckMaintenanceRoutes(root.path, selfBinary);
}

TEST(ConfigMenu, ServerLaunch) {
  TemporaryRoot root;
  CheckServerLaunch(root.path, selfBinary);
}

}  // namespace

int wmain(int argc, wchar_t** argv) {
  // Copied fixture executables must never invoke the test runner or live IME.
  if (argc == 1 &&
      std::filesystem::path(argv[0]).filename() == L"WeaselServer.exe") {
    std::ofstream marker("server.received");
    return marker ? 0 : 1;
  }
  if (argc == 2 && (std::wstring(argv[1]) == L"deploy" ||
                    std::wstring(argv[1]) == L"sync")) {
    std::ofstream marker(
        std::filesystem::path(std::wstring(argv[1]) + L".received"));
    return marker ? 0 : 1;
  }
  selfBinary = std::filesystem::absolute(argv[0]);
  testing::InitGoogleTest(&argc, argv);
  if (argc != 3) {
    std::cerr << "Pass WeaselServer.exe and the TSF DLL\n";
    return 1;
  }
  serverBinary = std::filesystem::absolute(argv[1]);
  tsfBinary = std::filesystem::absolute(argv[2]);
  return RUN_ALL_TESTS();
}
