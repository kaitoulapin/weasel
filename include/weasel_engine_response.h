#pragma once
#include <cstddef>
#include <cstdint>
#include <string>
#include <weasel_session_registry.h>
#include <weasel_style_snapshot.h>

extern "C" int weasel_engine_build_response(
    const WeaselEngine*,
    WeaselSessionRegistry*,
    uint32_t,
    const weasel::style_data::Style*,
    void*,
    int (*)(void*, const wchar_t*, size_t, wchar_t*, size_t),
    int (*)(void*, const wchar_t*, size_t, const wchar_t*, size_t));

namespace weasel::engine {
// Collect API snapshots, assemble the legacy payload and synchronize style.
bool BuildResponse(const WeaselEngine*,
                   WeaselSessionRegistry*,
                   uint32_t,
                   const style_data::Style&,
                   std::wstring&,
                   std::wstring&);

}  // namespace weasel::engine
