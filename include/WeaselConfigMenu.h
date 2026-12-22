#pragma once

#include <windows.h>
#include <array>
#include <filesystem>
#include <optional>
#include <string>
#include <system_error>
#include <resource.h>

namespace weasel {

inline std::filesystem::path ConfigUIPath(const std::filesystem::path& root) {
  return root / L"weasel-config-ui.exe";
}

inline bool HasConfigUI(const std::filesystem::path& root) {
  if (root.empty())
    return false;
  std::error_code error;
  return std::filesystem::is_regular_file(ConfigUIPath(root), error);
}

inline constexpr std::array<UINT, 4> kConfigMenuCommands{
    ID_WEASELTRAY_SETTINGS, ID_WEASELTRAY_INPUT_SCHEMES,
    ID_WEASELTRAY_APPEARANCE, ID_WEASELTRAY_DICT_MANAGEMENT};

struct ConfigMenuLaunch {
  std::filesystem::path executable;
  std::wstring arguments;
};

inline std::optional<ConfigMenuLaunch> ResolveConfigMenuCommand(
    const std::filesystem::path& root,
    UINT command) {
  if (!HasConfigUI(root)) {
    // Keep settings available on packages without GPUI. Page-specific
    // shortcuts are deliberately unavailable there.
    if (command == ID_WEASELTRAY_SETTINGS)
      return ConfigMenuLaunch{root / L"WeaselDeployer.exe", L""};
    return std::nullopt;
  }

  const auto ui = ConfigUIPath(root);
  switch (command) {
    case ID_WEASELTRAY_SETTINGS:
      return ConfigMenuLaunch{ui, L""};
    case ID_WEASELTRAY_INPUT_SCHEMES:
      return ConfigMenuLaunch{ui, L"--page schemes"};
    case ID_WEASELTRAY_APPEARANCE:
      return ConfigMenuLaunch{ui, L"--page themes"};
    case ID_WEASELTRAY_DICT_MANAGEMENT:
      return ConfigMenuLaunch{ui, L"--page dictionaries"};
    default:
      return std::nullopt;
  }
}

// The installer currently includes GPUI only on supported Windows systems.
// Do not offer direct page shortcuts when the configuration panel is absent.
inline void PruneConfigMenu(HMENU menu, const std::filesystem::path& root) {
  if (HasConfigUI(root))
    return;
  DeleteMenu(menu, ID_WEASELTRAY_INPUT_SCHEMES, MF_BYCOMMAND);
  DeleteMenu(menu, ID_WEASELTRAY_APPEARANCE, MF_BYCOMMAND);
  DeleteMenu(menu, ID_WEASELTRAY_DICT_MANAGEMENT, MF_BYCOMMAND);
}

}  // namespace weasel