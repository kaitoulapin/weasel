#include <windows.h>
#include <wil/resource.h>
#include <filesystem>
#include <string>
#include <vector>

namespace {
// Read the owner of the actual desktop shell, not an arbitrary explorer.exe
// (which could belong to another session or another account).
wil::unique_handle desktop_token(DWORD access) {
  DWORD pid = 0;
  GetWindowThreadProcessId(GetShellWindow(), &pid);
  if (!pid)
    return {};
  wil::unique_handle process{
      OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, pid)};
  wil::unique_handle token;
  if (!process || !OpenProcessToken(process.get(), access, token.put()))
    return {};
  return token;
}

std::vector<BYTE> token_user(HANDLE token) {
  DWORD size = 0;
  GetTokenInformation(token, TokenUser, nullptr, 0, &size);
  if (!size)
    return {};
  std::vector<BYTE> data(size);
  if (!GetTokenInformation(token, TokenUser, data.data(), size, &size))
    return {};
  return data;
}

// 0: same user, ordinary desktop; 1: same user, elevated desktop;
// -1: query failed; -2: different user.
int desktop_state(HANDLE shell) {
  wil::unique_handle current;
  if (!OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, current.put()))
    return -1;
  const auto ours = token_user(current.get());
  const auto theirs = token_user(shell);
  if (ours.empty() || theirs.empty())
    return -1;
  if (!EqualSid(reinterpret_cast<const TOKEN_USER*>(ours.data())->User.Sid,
                reinterpret_cast<const TOKEN_USER*>(theirs.data())->User.Sid))
    return -2;
  TOKEN_ELEVATION elevation{};
  DWORD size = 0;
  if (!GetTokenInformation(shell, TokenElevation, &elevation, sizeof(elevation),
                           &size))
    return -1;
  return elevation.TokenIsElevated ? 1 : 0;
}
}  // namespace

extern "C" int weasel_portable_desktop_state() noexcept {
  try {
    if (!GetShellWindow())
      return -3;  // No desktop shell (e.g. a non-interactive session).
    const auto shell = desktop_token(TOKEN_QUERY);
    return shell ? desktop_state(shell.get()) : -1;
  } catch (...) {
    return -1;
  }
}

// Run only the fixed sibling server executable, using the current desktop's
// ordinary token. Never run with another account or fall back to elevation.
extern "C" DWORD weasel_portable_run_server(const wchar_t* root,
                                            int stop) noexcept {
  try {
    const auto shell = desktop_token(TOKEN_QUERY | TOKEN_DUPLICATE);
    if (!shell)
      return ERROR_ACCESS_DENIED;
    if (desktop_state(shell.get()) != 0)
      return ERROR_ACCESS_DENIED;
    wil::unique_handle token;
    if (!DuplicateTokenEx(
            shell.get(), TOKEN_QUERY | TOKEN_DUPLICATE | TOKEN_ASSIGN_PRIMARY,
            nullptr, SecurityImpersonation, TokenPrimary, token.put()))
      return GetLastError();

    const auto executable = std::filesystem::path(root) / L"WeaselServer.exe";
    std::wstring command = L"\"" + executable.wstring() + L"\"";
    if (stop)
      command += L" /quit";
    STARTUPINFOW startup{};
    startup.cb = sizeof(startup);
    PROCESS_INFORMATION process{};
    if (!CreateProcessWithTokenW(token.get(), 0, executable.c_str(),
                                 command.data(), CREATE_NO_WINDOW, nullptr,
                                 root, &startup, &process))
      return GetLastError();
    wil::unique_handle thread{process.hThread};
    wil::unique_handle child{process.hProcess};
    if (!stop)
      return ERROR_SUCCESS;
    if (WaitForSingleObject(child.get(), INFINITE) != WAIT_OBJECT_0)
      return GetLastError();
    DWORD code = 1;
    if (!GetExitCodeProcess(child.get(), &code))
      return GetLastError();
    return code;
  } catch (...) {
    return ERROR_GEN_FAILURE;
  }
}
