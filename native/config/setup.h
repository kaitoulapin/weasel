#pragma once

#include <windows.h>

// Rust owns the calling context. Keep the C ABI stable and never unwind across
// it.
extern "C" int weasel_setup_is_admin() noexcept;
extern "C" int weasel_setup_elevate(const wchar_t* arguments) noexcept;
extern "C" int weasel_setup_register(unsigned short language,
                                     int installing,
                                     int clean_legacy) noexcept;
extern "C" unsigned short weasel_setup_saved_language() noexcept;
extern "C" int weasel_portable_desktop_state() noexcept;
extern "C" HRESULT weasel_portable_start_server(const wchar_t* root) noexcept;
