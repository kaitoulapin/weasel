#include <WeaselConfigMenu.h>
#include <WeaselConfigCli.h>
#include <WeaselProcess.h>
#include <WeaselIPC.h>
#include <WeaselIPCData.h>
#include <fstream>
#include <iostream>
#include <memory>
#include <stdexcept>

namespace {

static_assert(sizeof(weasel::PipeMessage) == 12);
static_assert(WEASEL_IPC_START_MAINTENANCE == 0x8009);
static_assert(WEASEL_IPC_END_MAINTENANCE == 0x800a);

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
  for (const auto id : weasel::kConfigMenuCommands) {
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
    std::filesystem::remove(path / L"WeaselServer.exe", error);
    std::filesystem::remove(path / L"server.received", error);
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

void CheckServerLaunch(const std::filesystem::path& root,
                       const std::filesystem::path& self) {
  Check(!weasel::LaunchLocalProgram(root, L"WeaselServer.exe"),
        "missing server should not launch");
  Check(!weasel::LaunchLocalProgram({}, L"WeaselServer.exe"),
        "an empty install directory should not launch a server");
  // The fixture path contains spaces. It writes the marker only when invoked
  // with no extra arguments; the marker must appear in the install directory.
  std::filesystem::copy_file(self, root / L"WeaselServer.exe");
  std::unique_ptr<void, decltype(&CloseHandle)> process(
      weasel::StartLocalProgram(root, L"WeaselServer.exe"), CloseHandle);
  Check(process != nullptr, "failed to launch server fixture");
  Check(WaitForSingleObject(process.get(), 10000) == WAIT_OBJECT_0,
        "server fixture did not exit");
  DWORD code = 1;
  Check(GetExitCodeProcess(process.get(), &code) && code == 0,
        "server fixture exited unsuccessfully");
  Check(std::filesystem::exists(root / L"server.received"),
        "server fixture received wrong arguments or working directory");
}

void CheckLaunchRoutes(const std::filesystem::path& root) {
  for (const auto id : weasel::kConfigMenuCommands)
    Check(!weasel::ResolveConfigMenuCommand(root, id),
          "configuration entry must be unavailable without GPUI");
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
    Check(argc == 3, "pass WeaselServer.exe and the TSF DLL");
    TemporaryRoot root;
    for (const auto language : {0x0804, 0x0404, 0x0409})
      CheckResource(argv[1], IDR_MENU_POPUP, language, root.path);
    for (const auto resource :
         {IDR_MENU_POPUP, IDR_MENU_POPUP_HANS, IDR_MENU_POPUP_HANT})
      CheckResource(argv[2], resource, 0, root.path);
    CheckLaunchRoutes(root.path);
    CheckMaintenanceRoutes(root.path, std::filesystem::absolute(argv[0]));
    CheckServerLaunch(root.path, std::filesystem::absolute(argv[0]));
    std::cout << "Six compiled menus, four GUI routes and two native CLI "
                 "launches and one server "
                 "launch verified.\n";
    return 0;
  } catch (const std::exception& error) {
    std::cerr << error.what() << '\n';
    return 1;
  }
}