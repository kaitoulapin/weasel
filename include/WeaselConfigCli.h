#pragma once

#include <windows.h>
#include <filesystem>
#include <string>

namespace weasel {

enum class ConfigMaintenance { Deploy, Sync };

// The caller owns the returned process handle. The CLI has its own
// maintenance transaction, so do not wait for it on the IPC message thread.
inline HANDLE StartConfigMaintenance(const std::filesystem::path& root,
                                     ConfigMaintenance action) {
  const auto executable = root / L"weasel-config.exe";
  const wchar_t* verb =
      action == ConfigMaintenance::Deploy ? L"deploy" : L"sync";
  std::wstring arguments = L"\"" + executable.wstring() + L"\" " + verb;
  STARTUPINFOW startup{};
  startup.cb = sizeof(startup);
  PROCESS_INFORMATION process{};
  // Explicit application name, no command shell and no flashing console.
  if (!CreateProcessW(executable.c_str(), arguments.data(), nullptr, nullptr,
                      FALSE, CREATE_NO_WINDOW, nullptr, root.c_str(), &startup,
                      &process)) {
    return nullptr;
  }
  CloseHandle(process.hThread);
  return process.hProcess;
}

inline bool LaunchConfigMaintenance(const std::filesystem::path& root,
                                    ConfigMaintenance action) {
  const HANDLE process = StartConfigMaintenance(root, action);
  if (!process)
    return false;
  CloseHandle(process);
  return true;
}

}  // namespace weasel
