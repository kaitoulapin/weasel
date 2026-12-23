#pragma once
#include <cstddef>
#include <cstdint>
#include <string>
#include <weasel_session_registry.h>
#include <WeaselIPCData.h>

struct WeaselWideText {
  const wchar_t* data = nullptr;
  size_t len = 0;
};

struct WeaselAssemblyOptions {
  WeaselWideText mark;
  int preedit_type, label_enabled, comment_enabled, inline_preedit,
      reserve_mark_space;
};

extern "C" int weasel_engine_build_response(
    const WeaselEngine*,
    WeaselSessionRegistry*,
    uint32_t,
    const WeaselAssemblyOptions*,
    void*,
    int (*)(void*, const wchar_t*, size_t, wchar_t*, size_t),
    int (*)(void*, WeaselWideText*),
    int (*)(void*, const wchar_t*, size_t, const wchar_t*, size_t));

namespace weasel::engine {
// Collect API snapshots, assemble the legacy payload and synchronize style.
bool BuildResponse(const WeaselEngine*,
                   WeaselSessionRegistry*,
                   uint32_t,
                   const UIStyle&,
                   std::wstring&,
                   std::wstring&);

inline WeaselWideText WideText(const std::wstring& value) {
  return {value.data(), value.size()};
}

}  // namespace weasel::engine
