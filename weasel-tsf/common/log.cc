module;
#ifndef WIN32_LEAN_AND_MEAN
#define WIN32_LEAN_AND_MEAN
#endif
#include <windows.h>
#include <ctime>

module weasel.log;
import std;
import weasel.text;

namespace weasel {
namespace {
std::atomic<int>& current_level() noexcept {
  static std::atomic<int> level{0};
  return level;
}
constexpr int fractional_digits = 6;
constexpr std::size_t message_buffer_size = 512;

std::string timestamp() {
  using namespace std::chrono;
  const auto now = system_clock::now();
  const auto seconds = system_clock::to_time_t(now);
  const auto micros = duration_cast<microseconds>(now.time_since_epoch());
  std::tm local{};
  localtime_s(&local, &seconds);
  std::ostringstream out;
  out << std::put_time(&local, "%Y%m%d %H:%M:%S") << '.'
      << std::setw(fractional_digits) << std::setfill('0')
      << micros.count() %
             duration_cast<microseconds>(std::chrono::seconds{1}).count();
  return out.str();
}
}  // namespace

int get_log_level() noexcept {
  return current_level().load(std::memory_order_relaxed);
}
void set_log_level(int level) noexcept {
  current_level().store((std::max)(0, level), std::memory_order_relaxed);
}
void load_log_level() {
  DWORD value = 0;
  DWORD bytes = sizeof(value);
  const auto result =
      RegGetValueW(HKEY_CURRENT_USER, L"Software\\Rime\\Weasel", L"LogLevel",
                   RRF_RT_REG_DWORD, nullptr, &value, &bytes);
  set_log_level(result == ERROR_SUCCESS ? static_cast<int>(value) : 0);
}

debug_stream::debug_stream(std::source_location location) {
  if (get_log_level() > 0) {
    stream_.emplace();
    *this << "[" << timestamp() << " " << location.file_name() << ":"
          << location.line() << "] ";
  }
}

debug_stream::debug_stream(log_level level, std::source_location location)
    : debug_stream(location) {
  if (!stream_)
    return;
  switch (level) {
    case log_level::info:
      *this << "INFO: ";
      break;
    case log_level::warning:
      *this << "WARNING: ";
      break;
    case log_level::error:
      *this << "ERROR: ";
      break;
  }
}

debug_stream::~debug_stream() noexcept {
  if (stream_) {
    try {
      OutputDebugStringW(stream_->str().c_str());
    } catch (...) {
      // Diagnostics must not terminate the application on allocation failure.
    }
  }
}

debug_stream& debug_stream::operator<<(const char* value) {
  if (stream_ && value)
    *stream_ << u8tow(value);
  return *this;
}
debug_stream& debug_stream::operator<<(const std::string& value) {
  if (stream_)
    *stream_ << acptow(value);
  return *this;
}

debug_stream log(log_level level, std::source_location location) {
  return debug_stream(level, location);
}

std::string hresult_to_string(HRESULT result) {
  if (SUCCEEDED(result))
    return "Success";
  std::array<char, message_buffer_size> buffer{};
  const DWORD size = FormatMessageA(
      FORMAT_MESSAGE_FROM_SYSTEM | FORMAT_MESSAGE_IGNORE_INSERTS, nullptr,
      result, 0, buffer.data(), static_cast<DWORD>(buffer.size()), nullptr);
  return size ? std::string(buffer.data(), size) : "Unknown HRESULT error";
}

// Preserve the original strict S_OK contract of the rendering helpers,
// including their handling of S_FALSE.
void check_hresult(HRESULT result, std::source_location location) {
  if (result != S_OK) {
    debug_stream(location) << hresult_to_string(result);
    throw com_error{result};
  }
}
}  // namespace weasel
