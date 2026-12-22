#include <windows.h>
#include <msctf.h>
#include <shellapi.h>
#include <objbase.h>
#include <cstdio>
#include <filesystem>
#include <string>
#include <stdexcept>
#include <vector>

#include <WeaselConstants.h>

namespace {
namespace fs = std::filesystem;
constexpr wchar_t kWerKey[] =
    L"SOFTWARE\\Microsoft\\Windows\\Windows Error "
    L"Reporting\\LocalDumps\\WeaselServer.exe";
constexpr GUID kTextService = {0xa3f4cded,
                               0xb1e9,
                               0x41ee,
                               {0x9c, 0xa6, 0x7b, 0x4d, 0xd, 0xe6, 0xcb, 0xa}};
constexpr GUID kProfile = {0x3d02cab6,
                           0x2b8e,
                           0x4781,
                           {0xba, 0x20, 0x1c, 0x92, 0x67, 0x52, 0x94, 0x67}};

struct Handle {
  HANDLE value = nullptr;
  ~Handle() {
    if (value)
      CloseHandle(value);
  }
};
struct ComApartment {
  HRESULT status = CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED);
  ~ComApartment() {
    if (SUCCEEDED(status))
      CoUninitialize();
  }
};

int error(const wchar_t* operation, DWORD code) {
  fwprintf(stderr, L"%ls failed (Windows error %lu)\n", operation, code);
  return 1;
}

const wchar_t* profile_name(LANGID language) {
  switch (language) {
    case 0x0804:
      return L"hans";
    case 0x0404:
      return L"hant";
    case 0x0c04:
      return L"hongkong";
    case 0x1404:
      return L"macau";
    case 0x1004:
      return L"singapore";
    default:
      return nullptr;
  }
}

fs::path module_path() {
  wchar_t path[32768];
  const DWORD length = GetModuleFileNameW(nullptr, path, ARRAYSIZE(path));
  if (!length || length >= ARRAYSIZE(path))
    throw std::runtime_error("Cannot determine executable path");
  return fs::path(path);
}

fs::path system_directory(UINT(WINAPI* query)(LPWSTR, UINT)) {
  wchar_t path[MAX_PATH];
  const UINT length = query(path, ARRAYSIZE(path));
  if (!length || length >= ARRAYSIZE(path))
    throw std::runtime_error("Cannot determine Windows system directory");
  return fs::path(path);
}

struct SystemTarget {
  fs::path access_directory;     // Path as seen by this process.
  fs::path canonical_directory;  // Path as seen by the matching regsvr32.
  std::wstring suffix;
  bool arm64x = false;
};

// Query the host, not the CLI's PE architecture. Native 64-bit CLI builds
// must still register the x86 DLL, and a WOW64 CLI must reach System32.
std::vector<SystemTarget> system_targets() {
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
  std::vector<SystemTarget> targets = {{x86, x86, L""}};
  if (native_machine == IMAGE_FILE_MACHINE_ARM64) {
    using GuestSupported = HRESULT(WINAPI*)(USHORT, BOOL*);
    using GuestDirectory = UINT(WINAPI*)(LPWSTR, UINT, WORD);
    const auto supported = reinterpret_cast<GuestSupported>(GetProcAddress(
        GetModuleHandleW(L"kernel32.dll"), "IsWow64GuestMachineSupported"));
    const auto directory = reinterpret_cast<GuestDirectory>(GetProcAddress(
        GetModuleHandleW(L"kernelbase.dll"), "GetSystemWow64Directory2W"));
    BOOL arm32 = FALSE;
    wchar_t path[MAX_PATH];
    if (supported && directory &&
        supported(IMAGE_FILE_MACHINE_ARMNT, &arm32) == S_OK && arm32 &&
        directory(path, ARRAYSIZE(path), IMAGE_FILE_MACHINE_ARMNT) > 0)
      targets.push_back({path, path, L"ARM"});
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
  for (int i = 0; i < 10; ++i) {
    const auto old = file.wstring() + L".old." + std::to_wstring(i);
    if (MoveFileExW(file.c_str(), old.c_str(), MOVEFILE_REPLACE_EXISTING)) {
      const auto pending = canonical.wstring() + L".old." + std::to_wstring(i);
      // Sysnative is a virtual alias available only to WOW64 callers. The
      // reboot queue must contain the actual native System32 path.
      if (file != canonical) {
        void* previous = nullptr;
        if (!Wow64DisableWow64FsRedirection(&previous))
          return false;
        const BOOL queued =
            MoveFileExW(pending.c_str(), nullptr, MOVEFILE_DELAY_UNTIL_REBOOT);
        const BOOL restored = Wow64RevertWow64FsRedirection(previous);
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
  ITfInputProcessorProfiles* profiles = nullptr;
  if (SUCCEEDED(CoCreateInstance(CLSID_TF_InputProcessorProfiles, nullptr,
                                 CLSCTX_INPROC_SERVER,
                                 IID_ITfInputProcessorProfiles,
                                 reinterpret_cast<void**>(&profiles)))) {
    if (enable) {
      profiles->EnableLanguageProfile(kTextService, language, kProfile, TRUE);
      profiles->EnableLanguageProfileByDefault(kTextService, language, kProfile,
                                               TRUE);
    } else {
      profiles->RemoveLanguageProfile(kTextService, language, kProfile);
    }
    profiles->Release();
  }
}

int register_dll(const SystemTarget& target, LANGID language, bool install) {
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
  Handle thread{process.hThread};
  Handle child{process.hProcess};
  DWORD code = 1;
  if (WaitForSingleObject(child.value, INFINITE) != WAIT_OBJECT_0 ||
      !GetExitCodeProcess(child.value, &code))
    return error(L"Wait for regsvr32", GetLastError());
  return code == 0 ? 0 : error(L"regsvr32", code);
}

LSTATUS set_value(HKEY root,
                  const wchar_t* key,
                  const wchar_t* name,
                  const void* value,
                  DWORD size,
                  DWORD type,
                  REGSAM view = 0) {
  HKEY handle = nullptr;
  const auto result =
      RegCreateKeyExW(root, key, 0, nullptr, 0, KEY_SET_VALUE | view, nullptr,
                      &handle, nullptr);
  if (result != ERROR_SUCCESS)
    return result;
  const auto status = RegSetValueExW(handle, name, 0, type,
                                     static_cast<const BYTE*>(value), size);
  RegCloseKey(handle);
  return status;
}

LSTATUS set_string(HKEY root,
                   const wchar_t* key,
                   const wchar_t* name,
                   const std::wstring& value,
                   REGSAM view = 0) {
  return set_value(root, key, name, value.c_str(),
                   static_cast<DWORD>((value.size() + 1) * sizeof(wchar_t)),
                   REG_SZ, view);
}

LSTATUS set_dword(HKEY root,
                  const wchar_t* key,
                  const wchar_t* name,
                  DWORD value,
                  REGSAM view = 0) {
  return set_value(root, key, name, &value, sizeof(value), REG_DWORD, view);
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
  auto status = set_string(HKEY_LOCAL_MACHINE, WEASEL_REG_KEY, L"WeaselRoot",
                           directory.wstring(), KEY_WOW64_32KEY);
  if (status == ERROR_SUCCESS)
    status = set_string(HKEY_LOCAL_MACHINE, WEASEL_REG_KEY, L"ServerExecutable",
                        L"WeaselServer.exe", KEY_WOW64_32KEY);
  if (status == ERROR_SUCCESS)
    status = set_string(HKEY_CURRENT_USER, WEASEL_REG_KEY, L"Profile",
                        profile_name(language));
  if (status == ERROR_SUCCESS)
    status = set_dword(HKEY_CURRENT_USER, WEASEL_REG_KEY, L"Hant",
                       language == 0x0404);
  if (status != ERROR_SUCCESS)
    return error(L"Write setup metadata", status);

  wchar_t temp[MAX_PATH];
  const DWORD length =
      ExpandEnvironmentStringsW(L"%TEMP%\\rime.weasel", temp, ARRAYSIZE(temp));
  if (length > 0 && length <= ARRAYSIZE(temp)) {
    std::error_code ignored;
    fs::create_directories(temp, ignored);
    set_string(HKEY_LOCAL_MACHINE, kWerKey, L"DumpFolder", temp,
               KEY_WOW64_64KEY);
  }
  set_dword(HKEY_LOCAL_MACHINE, kWerKey, L"DumpType", 0, KEY_WOW64_64KEY);
  set_dword(HKEY_LOCAL_MACHINE, kWerKey, L"CustomDumpFlags", 0,
            KEY_WOW64_64KEY);
  set_dword(HKEY_LOCAL_MACHINE, kWerKey, L"DumpCount", 10, KEY_WOW64_64KEY);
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
  RegDeleteKeyExW(HKEY_LOCAL_MACHINE, WEASEL_REG_KEY, KEY_WOW64_32KEY, 0);
  RegDeleteKeyExW(HKEY_LOCAL_MACHINE, RIME_REG_KEY, KEY_WOW64_32KEY, 0);
  RegDeleteKeyExW(HKEY_LOCAL_MACHINE, kWerKey, KEY_WOW64_64KEY, 0);
  return result;
}
}  // namespace

extern "C" int weasel_setup_is_admin() noexcept {
  SID_IDENTIFIER_AUTHORITY authority = SECURITY_NT_AUTHORITY;
  PSID administrators = nullptr;
  if (!AllocateAndInitializeSid(&authority, 2, SECURITY_BUILTIN_DOMAIN_RID,
                                DOMAIN_ALIAS_RID_ADMINS, 0, 0, 0, 0, 0, 0,
                                &administrators))
    return -1;
  BOOL member = FALSE;
  const BOOL success = CheckTokenMembership(nullptr, administrators, &member);
  FreeSid(administrators);
  return success ? (member ? 1 : 0) : -1;
}

extern "C" int weasel_setup_elevate(const wchar_t* arguments) noexcept {
  try {
    const auto executable = module_path();
    SHELLEXECUTEINFOW info{};
    info.cbSize = sizeof(info);
    info.fMask = SEE_MASK_NOASYNC | SEE_MASK_NOCLOSEPROCESS;
    info.lpVerb = L"runas";
    info.lpFile = executable.c_str();
    info.lpParameters = arguments;
    info.nShow = SW_SHOWNORMAL;
    if (!ShellExecuteExW(&info) || !info.hProcess)
      return error(L"Request administrator permission", GetLastError());
    Handle child{info.hProcess};
    DWORD code = 1;
    if (WaitForSingleObject(child.value, INFINITE) != WAIT_OBJECT_0 ||
        !GetExitCodeProcess(child.value, &code))
      return error(L"Wait for elevated setup", GetLastError());
    return static_cast<int>(code);
  } catch (...) {
    return 1;
  }
}

extern "C" int weasel_setup_register(unsigned short language,
                                     int installing,
                                     int clean_legacy) noexcept {
  try {
    if (!profile_name(language) || weasel_setup_is_admin() != 1)
      return 1;
    ComApartment com;
    if (FAILED(com.status))
      return error(L"Initialize COM", com.status);
    return installing ? install(language)
                      : uninstall(language, clean_legacy != 0);
  } catch (const std::exception& exception) {
    fprintf(stderr, "Native TSF setup: %s\n", exception.what());
    return 1;
  } catch (...) {
    return 1;
  }
}

extern "C" unsigned short weasel_setup_saved_language() noexcept {
  wchar_t profile[32]{};
  DWORD size = sizeof(profile);
  if (RegGetValueW(HKEY_CURRENT_USER, WEASEL_REG_KEY, L"Profile", RRF_RT_REG_SZ,
                   nullptr, profile, &size) == ERROR_SUCCESS) {
    for (const LANGID language : {0x0804, 0x0404, 0x0c04, 0x1404, 0x1004})
      if (wcscmp(profile, profile_name(language)) == 0)
        return language;
  }
  DWORD hant = 0;
  size = sizeof(hant);
  RegGetValueW(HKEY_CURRENT_USER, WEASEL_REG_KEY, L"Hant", RRF_RT_REG_DWORD,
               nullptr, &hant, &size);
  return hant ? 0x0404 : 0x0804;
}
