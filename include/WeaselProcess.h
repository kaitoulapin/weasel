#pragma once

#include <windows.h>
#include <filesystem>
#include <string>
#include <string_view>

namespace weasel {

// Start a sibling executable with the installation directory as its working
// directory. The caller owns the returned process handle, if any.
inline HANDLE StartLocalProgram(const std::filesystem::path& root,
                                const wchar_t* filename,
                                std::wstring_view arguments = {}) {
  if (root.empty() || !root.is_absolute())
    return nullptr;
  const auto executable = root / filename;
  std::wstring command = L"\"" + executable.wstring() + L"\"";
  if (!arguments.empty()) {
    command += L' ';
    command += arguments;
  }
  STARTUPINFOW startup{};
  startup.cb = sizeof(startup);
  PROCESS_INFORMATION process{};
  // No shell, inherited handles or transient command prompt.
  if (!CreateProcessW(executable.c_str(), command.data(), nullptr, nullptr,
                      FALSE, CREATE_NO_WINDOW, nullptr, root.c_str(), &startup,
                      &process)) {
    return nullptr;
  }
  CloseHandle(process.hThread);
  return process.hProcess;
}

inline bool LaunchLocalProgram(const std::filesystem::path& root,
                               const wchar_t* filename,
                               std::wstring_view arguments = {}) {
  const HANDLE process = StartLocalProgram(root, filename, arguments);
  if (!process)
    return false;
  CloseHandle(process);
  return true;
}

}  // namespace weasel
