#include "setup.h"
#include "setup_profile.h"
#include <msctf.h>
#include <shellapi.h>
#include <objbase.h>
#include <cstdio>
#include <wil/com.h>
#include <wil/resource.h>

import std;

namespace {
namespace fs = std::filesystem;
constexpr auto weasel_registry_key = L"Software\\Rime\\Weasel";
constexpr auto rime_registry_key = L"Software\\Rime";
constexpr auto wer_key =
    L"SOFTWARE\\Microsoft\\Windows\\Windows Error "
    L"Reporting\\LocalDumps\\WeaselServer.exe";
constexpr std::size_t max_module_path = 32768;
constexpr int max_retirement_slots = 10;
constexpr DWORD max_crash_dumps = 10;
constexpr std::size_t profile_buffer_size = 32;
constexpr GUID text_service = {0xa3f4cded,
                               0xb1e9,
                               0x41ee,
                               {0x9c, 0xa6, 0x7b, 0x4d, 0xd, 0xe6, 0xcb, 0xa}};
constexpr GUID profile_id = {0x3d02cab6,
                             0x2b8e,
                             0x4781,
                             {0xba, 0x20, 0x1c, 0x92, 0x67, 0x52, 0x94, 0x67}};

using weasel::setup::profile_name;

int error(const wchar_t* operation, DWORD code) {
  std::fputws(
      std::format(L"{} failed (Windows error {})\n", operation, code).c_str(),
      stderr);
  return 1;
}

fs::path module_path() {
  std::array<wchar_t, max_module_path> path{};
  const auto length =
      GetModuleFileNameW(nullptr, path.data(), static_cast<DWORD>(path.size()));
  if (!length || length >= path.size())
    throw std::runtime_error("Cannot determine executable path");
  return fs::path(std::wstring_view(path.data(), length));
}

fs::path system_directory(UINT(WINAPI* query)(LPWSTR, UINT)) {
  std::array<wchar_t, MAX_PATH> path{};
  const auto length = query(path.data(), static_cast<UINT>(path.size()));
  if (!length || length >= path.size())
    throw std::runtime_error("Cannot determine Windows system directory");
  return fs::path(std::wstring_view(path.data(), length));
}

struct system_target {
  fs::path access_directory;     // Path as seen by this process.
  fs::path canonical_directory;  // Path as seen by the matching regsvr32.
  std::wstring suffix;
  bool arm64x = false;
};

// Query the host, not the CLI's PE architecture. Native 64-bit CLI builds
// must still register the x86 DLL, and a WOW64 CLI must reach System32.
std::vector<system_target> system_targets() {
  USHORT process_machine = IMAGE_FILE_MACHINE_UNKNOWN;
  USHORT native_machine = IMAGE_FILE_MACHINE_UNKNOWN;
  if (!IsWow64Process2(GetCurrentProcess(), &process_machine, &native_machine))
    throw std::runtime_error("IsWow64Process2 failed");
  const auto windows = system_directory(GetSystemWindowsDirectoryW);
  const auto canonical = windows / L"System32";
  if (native_machine == IMAGE_FILE_MACHINE_I386)
    return {{canonical, canonical, L""}};
  const auto x86 = system_directory(GetSystemWow64DirectoryW);
  const auto native_access =
      sizeof(void*) == 4 ? windows / L"Sysnative" : canonical;
  std::vector<system_target> targets = {{x86, x86, L""}};
  if (native_machine == IMAGE_FILE_MACHINE_ARM64) {
    using guest_supported = decltype(&::IsWow64GuestMachineSupported);
    using guest_directory = decltype(&::GetSystemWow64Directory2W);
    // Optional Windows exports require a typed FARPROC conversion.
    // NOLINTBEGIN(cppcoreguidelines-pro-type-reinterpret-cast)
    const auto supported = reinterpret_cast<guest_supported>(GetProcAddress(
        GetModuleHandleW(L"kernel32.dll"), "IsWow64GuestMachineSupported"));
    const auto directory = reinterpret_cast<guest_directory>(GetProcAddress(
        GetModuleHandleW(L"kernelbase.dll"), "GetSystemWow64Directory2W"));
    // NOLINTEND(cppcoreguidelines-pro-type-reinterpret-cast)
    BOOL arm32 = FALSE;
    std::array<wchar_t, MAX_PATH> path{};
    if (supported && directory &&
        supported(IMAGE_FILE_MACHINE_ARMNT, &arm32) == S_OK && arm32) {
      const auto length = directory(path.data(), static_cast<UINT>(path.size()),
                                    IMAGE_FILE_MACHINE_ARMNT);
      if (length > 0 && length < path.size()) {
        const fs::path arm_path(std::wstring_view(path.data(), length));
        targets.push_back({arm_path, arm_path, L"ARM"});
      }
    }
    targets.push_back({native_access, canonical, L"ARM64X", true});
  } else {
    targets.push_back({native_access, canonical, L"x64"});
  }
  return targets;
}

// Loaded TSF DLLs cannot always be replaced or deleted immediately. Rename
// the locked file and let Windows delete that exact file at the next reboot.
bool retire_file(const fs::path& file, const fs::path& canonical) {
  if (DeleteFileW(file.c_str()) || GetLastError() == ERROR_FILE_NOT_FOUND ||
      GetLastError() == ERROR_PATH_NOT_FOUND)
    return true;
  for (int i = 0; i < max_retirement_slots; ++i) {
    const auto old = file.wstring() + L".old." + std::to_wstring(i);
    if (MoveFileExW(file.c_str(), old.c_str(), MOVEFILE_REPLACE_EXISTING)) {
      const auto pending = canonical.wstring() + L".old." + std::to_wstring(i);
      // Sysnative is a virtual alias available only to WOW64 callers. The
      // reboot queue must contain the actual native System32 path.
      if (file != canonical) {
        void* previous = nullptr;
        if (!Wow64DisableWow64FsRedirection(&previous))
          return false;
        BOOL queued = FALSE;
        BOOL restored = FALSE;
        {
          const auto restore = wil::scope_exit(
              [&] { restored = Wow64RevertWow64FsRedirection(previous); });
          queued = MoveFileExW(pending.c_str(), nullptr,
                               MOVEFILE_DELAY_UNTIL_REBOOT);
        }
        return queued && restored;
      }
      return MoveFileExW(pending.c_str(), nullptr, MOVEFILE_DELAY_UNTIL_REBOOT);
    }
  }
  return false;
}

bool copy_file(const fs::path& source,
               const fs::path& destination,
               const fs::path& canonical) {
  if (CopyFileW(source.c_str(), destination.c_str(), FALSE))
    return true;
  return retire_file(destination, canonical) &&
         CopyFileW(source.c_str(), destination.c_str(), FALSE);
}

void enable_profile(LANGID language, bool enable) {
  wil::com_ptr_nothrow<ITfInputProcessorProfiles> profiles;
  if (SUCCEEDED(CoCreateInstance(CLSID_TF_InputProcessorProfiles, nullptr,
                                 CLSCTX_INPROC_SERVER,
                                 IID_PPV_ARGS(profiles.put())))) {
    if (enable) {
      profiles->EnableLanguageProfile(text_service, language, profile_id, TRUE);
      profiles->EnableLanguageProfileByDefault(text_service, language,
                                               profile_id, TRUE);
    } else {
      profiles->RemoveLanguageProfile(text_service, language, profile_id);
    }
  }
}

int register_dll(const system_target& target, LANGID language, bool install) {
  if (!SetEnvironmentVariableW(L"TEXTSERVICE_PROFILE", profile_name(language)))
    return error(L"SetEnvironmentVariableW", GetLastError());
  const auto app = target.access_directory / L"regsvr32.exe";
  const auto dll = target.canonical_directory / L"weasel.dll";
  std::wstring command = L"\"" + app.wstring() + L"\" /s " +
                         (install ? L"" : L"/u ") + L"\"" + dll.wstring() +
                         L"\"";
  STARTUPINFOW startup{};
  startup.cb = sizeof(startup);
  PROCESS_INFORMATION process{};
  if (!CreateProcessW(app.c_str(), command.data(), nullptr, nullptr, FALSE,
                      CREATE_NO_WINDOW, nullptr, nullptr, &startup, &process))
    return error(L"regsvr32", GetLastError());
  const wil::unique_handle thread{process.hThread};
  const wil::unique_handle child{process.hProcess};
  DWORD code = 1;
  if (WaitForSingleObject(child.get(), INFINITE) != WAIT_OBJECT_0 ||
      !GetExitCodeProcess(child.get(), &code))
    return error(L"Wait for regsvr32", GetLastError());
  return code == 0 ? 0 : error(L"regsvr32", code);
}

LSTATUS set_value(HKEY root,
                  const wchar_t* key,
                  const wchar_t* name,
                  std::span<const std::byte> value,
                  DWORD type,
                  REGSAM view = 0) {
  if (value.size() > (std::numeric_limits<DWORD>::max)())
    return ERROR_ARITHMETIC_OVERFLOW;
  wil::unique_hkey handle;
  const auto result =
      RegCreateKeyExW(root, key, 0, nullptr, 0, KEY_SET_VALUE | view, nullptr,
                      handle.put(), nullptr);
  if (result != ERROR_SUCCESS)
    return result;
  // The Win32 registry API consumes the exact object representation as BYTEs.
  // NOLINTBEGIN(cppcoreguidelines-pro-type-reinterpret-cast)
  return RegSetValueExW(handle.get(), name, 0, type,
                        reinterpret_cast<const BYTE*>(value.data()),
                        static_cast<DWORD>(value.size()));
  // NOLINTEND(cppcoreguidelines-pro-type-reinterpret-cast)
}

LSTATUS set_string(HKEY root,
                   const wchar_t* key,
                   const wchar_t* name,
                   const std::wstring& value,
                   REGSAM view = 0) {
  if (value.size() >= (std::numeric_limits<DWORD>::max)() / sizeof(wchar_t))
    return ERROR_ARITHMETIC_OVERFLOW;
  return set_value(root, key, name,
                   std::as_bytes(std::span{value.c_str(), value.size() + 1}),
                   REG_SZ, view);
}

LSTATUS set_dword(HKEY root,
                  const wchar_t* key,
                  const wchar_t* name,
                  DWORD value,
                  REGSAM view = 0) {
  return set_value(root, key, name, std::as_bytes(std::span{&value, 1}),
                   REG_DWORD, view);
}

int install(LANGID language) {
  const auto directory = module_path().parent_path();
  const auto targets = system_targets();
  // Check the complete payload before touching any system DLL.
  for (const auto& target : targets) {
    if (!fs::is_regular_file(directory /
                             (L"weasel" + target.suffix + L".dll")) ||
        (target.arm64x &&
         (!fs::is_regular_file(directory / L"weaselARM64.dll") ||
          !fs::is_regular_file(directory / L"weaselx64.dll"))))
      return error(L"Missing TSF installation files", ERROR_FILE_NOT_FOUND);
  }
  for (const auto& target : targets) {
    if (target.arm64x) {
      for (const auto* suffix : {L"ARM64", L"x64"}) {
        const auto name = std::wstring(L"weasel") + suffix + L".dll";
        if (!copy_file(directory / name, target.access_directory / name,
                       target.canonical_directory / name))
          return error(L"Copy TSF component", GetLastError());
      }
    }
    if (!copy_file(directory / (L"weasel" + target.suffix + L".dll"),
                   target.access_directory / L"weasel.dll",
                   target.canonical_directory / L"weasel.dll"))
      return error(L"Copy TSF DLL", GetLastError());
    if (register_dll(target, language, true))
      return 1;
  }
  enable_profile(language, true);
  // The original installer was x86, so both TSF architectures expect the
  // installation metadata in the 32-bit view. WER uses the native view.
  auto status = set_string(HKEY_LOCAL_MACHINE, weasel_registry_key,
                           L"WeaselRoot", directory.wstring(), KEY_WOW64_32KEY);
  if (status == ERROR_SUCCESS)
    status =
        set_string(HKEY_LOCAL_MACHINE, weasel_registry_key, L"ServerExecutable",
                   L"WeaselServer.exe", KEY_WOW64_32KEY);
  if (status == ERROR_SUCCESS)
    status = set_string(HKEY_CURRENT_USER, weasel_registry_key, L"Profile",
                        profile_name(language));
  if (status == ERROR_SUCCESS)
    status = set_dword(HKEY_CURRENT_USER, weasel_registry_key, L"Hant",
                       language == weasel::setup::hant_language);
  if (status != ERROR_SUCCESS)
    return error(L"Write setup metadata", status);

  std::array<wchar_t, MAX_PATH> temp{};
  const auto length = ExpandEnvironmentStringsW(
      L"%TEMP%\\rime.weasel", temp.data(), static_cast<DWORD>(temp.size()));
  if (length > 0 && length <= temp.size()) {
    std::error_code ignored;
    fs::create_directories(temp.data(), ignored);
    set_string(HKEY_LOCAL_MACHINE, wer_key, L"DumpFolder", temp.data(),
               KEY_WOW64_64KEY);
  }
  set_dword(HKEY_LOCAL_MACHINE, wer_key, L"DumpType", 0, KEY_WOW64_64KEY);
  set_dword(HKEY_LOCAL_MACHINE, wer_key, L"CustomDumpFlags", 0,
            KEY_WOW64_64KEY);
  set_dword(HKEY_LOCAL_MACHINE, wer_key, L"DumpCount", max_crash_dumps,
            KEY_WOW64_64KEY);
  return 0;
}

int uninstall(LANGID language, bool clean_legacy) {
  int result = 0;
  enable_profile(language, false);
  for (const auto& target : system_targets()) {
    const auto dll = target.access_directory / L"weasel.dll";
    if (fs::exists(dll))
      result |= register_dll(target, language, false);
    if (!retire_file(dll, target.canonical_directory / L"weasel.dll"))
      result |= error(L"Remove TSF DLL", GetLastError());
    if (target.arm64x) {
      for (const auto* suffix : {L"ARM64", L"x64"}) {
        const auto name = std::wstring(L"weasel") + suffix;
        if (!retire_file(target.access_directory / (name + L".dll"),
                         target.canonical_directory / (name + L".dll")))
          result |= error(L"Remove TSF component", GetLastError());
        if (clean_legacy &&
            !retire_file(target.access_directory / (name + L".ime"),
                         target.canonical_directory / (name + L".ime")))
          result |= error(L"Remove legacy IMM component", GetLastError());
      }
    }
    if (clean_legacy &&
        !retire_file(target.access_directory / L"weasel.ime",
                     target.canonical_directory / L"weasel.ime"))
      result |= error(L"Remove legacy IMM", GetLastError());
  }
  RegDeleteKeyExW(HKEY_LOCAL_MACHINE, weasel_registry_key, KEY_WOW64_32KEY, 0);
  RegDeleteKeyExW(HKEY_LOCAL_MACHINE, rime_registry_key, KEY_WOW64_32KEY, 0);
  RegDeleteKeyExW(HKEY_LOCAL_MACHINE, wer_key, KEY_WOW64_64KEY, 0);
  return result;
}
}  // namespace

std::int32_t weasel::native_setup::is_admin() noexcept {
  SID_IDENTIFIER_AUTHORITY authority = SECURITY_NT_AUTHORITY;
  wil::unique_sid administrators;
  if (!AllocateAndInitializeSid(&authority, 2, SECURITY_BUILTIN_DOMAIN_RID,
                                DOMAIN_ALIAS_RID_ADMINS, 0, 0, 0, 0, 0, 0,
                                administrators.put()))
    return -1;
  BOOL member = FALSE;
  const BOOL success =
      CheckTokenMembership(nullptr, administrators.get(), &member);
  return success ? (member ? 1 : 0) : -1;
}

std::int32_t weasel::native_setup::elevate(
    rust::Slice<const std::uint16_t> arguments) noexcept {
  try {
    const std::wstring parameters(arguments.begin(), arguments.end());
    if (parameters.contains(L'\0'))
      return 1;
    const auto executable = module_path();
    SHELLEXECUTEINFOW info{};
    info.cbSize = sizeof(info);
    info.fMask = SEE_MASK_NOASYNC | SEE_MASK_NOCLOSEPROCESS;
    info.lpVerb = L"runas";
    info.lpFile = executable.c_str();
    info.lpParameters = parameters.c_str();
    info.nShow = SW_SHOWNORMAL;
    if (!ShellExecuteExW(&info) || !info.hProcess)
      return error(L"Request administrator permission", GetLastError());
    const wil::unique_handle child{info.hProcess};
    DWORD code = 1;
    if (WaitForSingleObject(child.get(), INFINITE) != WAIT_OBJECT_0 ||
        !GetExitCodeProcess(child.get(), &code))
      return error(L"Wait for elevated setup", GetLastError());
    return static_cast<int>(code);
  } catch (...) {
    return 1;
  }
}

std::int32_t weasel::native_setup::register_profile(
    std::uint16_t language,
    bool installing,
    bool clean_legacy) noexcept {
  try {
    if (!profile_name(language) || is_admin() != 1)
      return 1;
    const auto initialized = CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED);
    const wil::unique_couninitialize_call apartment{SUCCEEDED(initialized)};
    if (FAILED(initialized))
      return error(L"Initialize COM", static_cast<DWORD>(initialized));
    return installing ? install(language) : uninstall(language, clean_legacy);
  } catch (const std::exception& exception) {
    std::fputs("Native TSF setup: ", stderr);
    std::fputs(exception.what(), stderr);
    std::fputc('\n', stderr);
    return 1;
  } catch (...) {
    return 1;
  }
}

std::uint16_t weasel::native_setup::saved_language() noexcept {
  std::array<wchar_t, profile_buffer_size> profile{};
  DWORD size = sizeof(profile);
  if (RegGetValueW(HKEY_CURRENT_USER, weasel_registry_key, L"Profile",
                   RRF_RT_REG_SZ, nullptr, profile.data(),
                   &size) == ERROR_SUCCESS) {
    for (const auto& entry : weasel::setup::profiles)
      if (std::wstring_view(profile.data()) == entry.name)
        return entry.language;
  }
  DWORD hant = 0;
  size = sizeof(hant);
  RegGetValueW(HKEY_CURRENT_USER, weasel_registry_key, L"Hant",
               RRF_RT_REG_DWORD, nullptr, &hant, &size);
  return hant ? weasel::setup::hant_language : weasel::setup::hans_language;
}
