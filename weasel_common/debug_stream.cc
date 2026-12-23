#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <chrono>
#include <iomanip>
#include <vector>
#include <WeaselUtility.h>

import weasel.text;

DebugStream& DebugStream::operator<<(const char* value) {
  if (enabled_ && value) {
    std::wstring wvalue(weasel::u8tow(value));  // utf-8
    ss << wvalue;
  }
  return *this;
}
DebugStream& DebugStream::operator<<(const std::string& value) {
  if (!enabled_)
    return *this;
  std::wstring wvalue(weasel::acptow(value));  // utf-8
  ss << wvalue;
  return *this;
}
