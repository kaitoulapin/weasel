#pragma once

#include <WeaselProcess.h>

namespace weasel {

enum class ConfigMaintenance { Deploy, Sync };

// The caller owns the returned process handle. The CLI has its own
// maintenance transaction, so do not wait for it on the IPC message thread.
inline HANDLE StartConfigMaintenance(const std::filesystem::path& root,
                                     ConfigMaintenance action) {
  const wchar_t* verb =
      action == ConfigMaintenance::Deploy ? L"deploy" : L"sync";
  return StartLocalProgram(root, L"weasel-config.exe", verb);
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
