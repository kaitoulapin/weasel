#pragma once
#include <atomic>
#include <filesystem>
#include <string>
#include <sstream>
#include <wrl/client.h>
using namespace Microsoft::WRL;

namespace fs = std::filesystem;

// data directories
std::filesystem::path WeaselSharedDataPath();
std::filesystem::path WeaselUserDataPath();
inline fs::path WeaselLogPath() {
  WCHAR _path[MAX_PATH] = {0};
  // default location
  ExpandEnvironmentStringsW(L"%TEMP%\\rime.weasel", _path, _countof(_path));
  fs::path path = fs::path(_path);
  if (!fs::exists(path)) {
    fs::create_directories(path);
  }
  return path;
}

inline BOOL IsUserDarkMode() {
  constexpr const LPCWSTR key =
      L"Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize";
  constexpr const LPCWSTR value = L"AppsUseLightTheme";

  DWORD type;
  DWORD data;
  DWORD size = sizeof(DWORD);
  LSTATUS st = RegGetValue(HKEY_CURRENT_USER, key, value, RRF_RT_REG_DWORD,
                           &type, &data, &size);

  if (st == ERROR_SUCCESS && type == REG_DWORD)
    return data == 0;
  return false;
}

// resource
std::string GetCustomResource(const char* name, const char* type);

inline std::wstring get_weasel_ime_name() {
  LANGID langId = GetUserDefaultUILanguage();

  if (langId == MAKELANGID(LANG_CHINESE, SUBLANG_CHINESE_TRADITIONAL) ||
      langId == MAKELANGID(LANG_CHINESE, SUBLANG_CHINESE_SIMPLIFIED) ||
      langId == MAKELANGID(LANG_CHINESE, SUBLANG_CHINESE_HONGKONG) ||
      langId == MAKELANGID(LANG_CHINESE, SUBLANG_CHINESE_SINGAPORE) ||
      langId == MAKELANGID(LANG_CHINESE, SUBLANG_CHINESE_MACAU)) {
    return L"小狼毫";
  } else {
    return L"Weasel";
  }
}

inline LONG RegGetStringValue(HKEY key,
                              LPCWSTR lpSubKey,
                              LPCWSTR lpValue,
                              std::wstring& value) {
  TCHAR szValue[MAX_PATH];
  DWORD dwBufLen = MAX_PATH;

  LONG lRes = RegGetValue(key, lpSubKey, lpValue, RRF_RT_REG_SZ, NULL, szValue,
                          &dwBufLen);
  if (lRes == ERROR_SUCCESS) {
    value = std::wstring(szValue);
  }
  return lRes;
}

inline std::atomic<int>& WeaselLogLevelStorage() {
  static std::atomic<int> level{0};
  return level;
}

inline int GetWeaselLogLevel() {
  return WeaselLogLevelStorage().load(std::memory_order_relaxed);
}

inline void SetWeaselLogLevel(int level) {
  WeaselLogLevelStorage().store(level < 0 ? 0 : level,
                                std::memory_order_relaxed);
}

inline void LoadWeaselLogLevelFromRegistry() {
  constexpr const LPCWSTR key = L"Software\\Rime\\Weasel";
  constexpr const LPCWSTR value = L"LogLevel";
  DWORD type = 0;
  DWORD data = 0;
  DWORD size = sizeof(data);
  const LSTATUS status = RegGetValue(HKEY_CURRENT_USER, key, value,
                                     RRF_RT_REG_DWORD, &type, &data, &size);
  if (status == ERROR_SUCCESS && type == REG_DWORD)
    SetWeaselLogLevel(static_cast<int>(data));
  else
    SetWeaselLogLevel(0);
}

inline bool IsWeaselLogEnabled() {
  return GetWeaselLogLevel() > 0;
}

inline std::string current_time();

class DebugStream {
 public:
  DebugStream() : enabled_(IsWeaselLogEnabled()) {}
  DebugStream(const char* file, int line) : enabled_(IsWeaselLogEnabled()) {
    if (enabled_)
      *this << "[" << current_time() << " " << file << ":" << line << "] ";
  }
  ~DebugStream() {
    if (enabled_)
      OutputDebugString(ss.str().c_str());
  }

  template <typename T>
  DebugStream& operator<<(const T& value) {
    if (enabled_)
      ss << value;
    return *this;
  }
  DebugStream& operator<<(const char* value);
  DebugStream& operator<<(const std::string& value);

 private:
  bool enabled_;
  std::wstringstream ss;
};
inline std::string current_time() {
  using namespace std::chrono;
  auto now = system_clock::now();
  auto time_point = system_clock::to_time_t(now);
  auto ns = duration_cast<microseconds>(now.time_since_epoch());
  std::tm tm;
  localtime_s(&tm, &time_point);
  std::ostringstream oss;
  oss << std::put_time(&tm, "%Y%m%d %H:%M:%S");
  oss << "." << std::setw(6) << std::setfill('0') << ns.count() % 1000000;
  return oss.str();
}

#define DEBUG DebugStream(__FILE__, __LINE__)

#define LOG(x) DEBUG << #x << ": "
#define DLOG(x) LOG(x)

using wstring = std::wstring;
using string = std::string;
template <typename T>
using vector = std::vector<T>;

inline string HRESULTToString(HRESULT hr) {
  if (SUCCEEDED(hr))
    return "Success";
  char buffer[512];
  DWORD dwFlags = FORMAT_MESSAGE_FROM_SYSTEM | FORMAT_MESSAGE_IGNORE_INSERTS;
  DWORD dwSize =
      FormatMessageA(dwFlags, nullptr, hr, 0, buffer, sizeof(buffer), nullptr);
  if (dwSize == 0)
    return "Unknown HRESULT error";
  return string(buffer);
}

struct ComException {
  HRESULT result;
  ComException(HRESULT const value) : result(value) {}
};

#define HR(result) HR_Impl(result, __FILE__, __LINE__)

inline void HR_Impl(HRESULT const result, const char* file, int line) {
  if (S_OK != result) {
    DebugStream() << "[" << current_time() << " " << file << ":" << line << "] "
                  << HRESULTToString(result);
    throw ComException(result);
  }
}
