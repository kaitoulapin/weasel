#include <WeaselConfigMenu.h>
#include <WeaselConfigCli.h>
#include <fstream>
#include <iostream>
#include <memory>
#include <stdexcept>

namespace {

void Check(bool condition, const char* message) {
  if (!condition)
    throw std::runtime_error(message);
}

void CheckMenu(HMENU menu, const std::filesystem::path& missing_root) {
  Check(menu != nullptr, "missing menu");
  HMENU popup = GetSubMenu(menu, 0);
  Check(popup != nullptr, "missing menu popup");
  for (size_t i = 0; i < weasel::kConfigMenuCommands.size(); ++i) {
    Check(GetMenuItemID(popup, static_cast<int>(i)) ==
              weasel::kConfigMenuCommands[i],
          "configuration entries must be first, in page order");
  }
  weasel::PruneConfigMenu(popup, missing_root);
  Check(GetMenuItemID(popup, 0) == ID_WEASELTRAY_SETTINGS,
        "settings must remain available without GPUI");
  for (const auto id : {ID_WEASELTRAY_INPUT_SCHEMES, ID_WEASELTRAY_APPEARANCE,
                        ID_WEASELTRAY_DICT_MANAGEMENT}) {
    Check(GetMenuState(popup, id, MF_BYCOMMAND) == UINT(-1),
          "unavailable GPUI page shortcut was not removed");
  }
  DestroyMenu(menu);
}

void CheckResource(const std::filesystem::path& binary,
                   UINT id,
                   WORD language,
                   const std::filesystem::path& missing_root) {
  HMODULE module =
      LoadLibraryExW(binary.c_str(), nullptr,
                     LOAD_LIBRARY_AS_DATAFILE | LOAD_LIBRARY_AS_IMAGE_RESOURCE);
  Check(module != nullptr, "could not load compiled binary resources");
  HRSRC resource =
      language
          ? FindResourceExW(module, RT_MENU, MAKEINTRESOURCEW(id), language)
          : FindResourceW(module, MAKEINTRESOURCEW(id), RT_MENU);
  Check(resource != nullptr, "could not find compiled menu");
  HGLOBAL data = LoadResource(module, resource);
  Check(data != nullptr, "could not load menu resource");
  CheckMenu(
      LoadMenuIndirectW(static_cast<const MENUTEMPLATEW*>(LockResource(data))),
      missing_root);
  FreeLibrary(module);
}

struct TemporaryRoot {
  std::filesystem::path path =
      std::filesystem::temp_directory_path() /
      (L"weasel config menu-" + std::to_wstring(GetCurrentProcessId()) + L"-" +
       std::to_wstring(GetTickCount64()));
  TemporaryRoot() {
    Check(std::filesystem::create_directory(path), "temporary root exists");
  }
  ~TemporaryRoot() {
    std::error_code error;
    std::filesystem::remove(weasel::ConfigUIPath(path), error);
    std::filesystem::remove(path / L"weasel-config.exe", error);
    std::filesystem::remove(path / L"deploy.received", error);
    std::filesystem::remove(path / L"sync.received", error);
    std::filesystem::remove(path, error);
  }
};

void CheckMaintenanceRoutes(const std::filesystem::path& root,
                            const std::filesystem::path& self) {
  Check(
      !weasel::LaunchConfigMaintenance(root, weasel::ConfigMaintenance::Deploy),
      "missing CLI should fail to launch");
  // Run this test executable as a stand-in for the packaged CLI. Verify the
  // child gets exactly one verb and the expected working directory, with
  // no live server or user dictionaries touched.
  std::filesystem::copy_file(self, root / L"weasel-config.exe");
  for (const auto action :
       {weasel::ConfigMaintenance::Deploy, weasel::ConfigMaintenance::Sync}) {
    std::unique_ptr<void, decltype(&CloseHandle)> process(
        weasel::StartConfigMaintenance(root, action), CloseHandle);
    Check(process != nullptr, "failed to launch CLI fixture");
    Check(WaitForSingleObject(process.get(), 10000) == WAIT_OBJECT_0,
          "CLI fixture did not exit");
    DWORD code = 1;
    Check(GetExitCodeProcess(process.get(), &code) && code == 0,
          "CLI fixture exited unsuccessfully");
    Check(std::filesystem::exists(root /
                                  (action == weasel::ConfigMaintenance::Deploy
                                       ? L"deploy.received"
                                       : L"sync.received")),
          "CLI fixture received wrong command or working directory");
  }
}

void CheckLaunchRoutes(const std::filesystem::path& root) {
  const auto old =
      weasel::ResolveConfigMenuCommand(root, ID_WEASELTRAY_SETTINGS);
  Check(old && old->executable == root / L"WeaselDeployer.exe" &&
            old->arguments.empty(),
        "legacy settings route missing without GPUI");
  Check(!weasel::ResolveConfigMenuCommand(root, ID_WEASELTRAY_INPUT_SCHEMES),
        "input schemes must be unavailable without GPUI");
  std::ofstream(weasel::ConfigUIPath(root)) << "fixture, never executed";
  const std::array<const wchar_t*, 4> arguments{
      L"", L"--page schemes", L"--page themes", L"--page dictionaries"};
  for (size_t i = 0; i < weasel::kConfigMenuCommands.size(); ++i) {
    const auto launch =
        weasel::ResolveConfigMenuCommand(root, weasel::kConfigMenuCommands[i]);
    Check(launch && launch->executable == weasel::ConfigUIPath(root) &&
              launch->arguments == arguments[i],
          "incorrect GPUI launch route");
  }
  HMENU popup = CreatePopupMenu();
  for (const auto id : weasel::kConfigMenuCommands)
    AppendMenuW(popup, MF_STRING, id, L"fixture");
  weasel::PruneConfigMenu(popup, root);
  Check(GetMenuItemCount(popup) == 4, "available GPUI links were removed");
  DestroyMenu(popup);
}

}  // namespace

int wmain(int argc, wchar_t** argv) {
  try {
    if (argc == 2 && (std::wstring(argv[1]) == L"deploy" ||
                      std::wstring(argv[1]) == L"sync")) {
      std::ofstream marker(
          std::filesystem::path(std::wstring(argv[1]) + L".received"));
      return marker ? 0 : 1;
    }
    Check(argc == 3, "pass WeaselServer.exe and the TSF DLL");
    TemporaryRoot root;
    for (const auto language : {0x0804, 0x0404, 0x0409})
      CheckResource(argv[1], IDR_MENU_POPUP, language, root.path);
    for (const auto resource :
         {IDR_MENU_POPUP, IDR_MENU_POPUP_HANS, IDR_MENU_POPUP_HANT})
      CheckResource(argv[2], resource, 0, root.path);
    CheckLaunchRoutes(root.path);
    CheckMaintenanceRoutes(root.path, std::filesystem::absolute(argv[0]));
    std::cout << "Six compiled menus, four GUI routes and two native CLI "
                 "launches verified.\n";
    return 0;
  } catch (const std::exception& error) {
    std::cerr << error.what() << '\n';
    return 1;
  }
}