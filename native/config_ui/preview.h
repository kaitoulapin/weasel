#pragma once

#include <windows.h>
#include <cstddef>
#include <cstdint>

// The settings UI and native tests use the same static C ABI. Exceptions must
// never cross this boundary. The handle owns a preview on the creating UI
// thread; destroy it on that thread. Other pointers borrow input/output buffers
// for the call only, and the caller supplies the indicated element counts.
extern "C" void* weasel_preview_create(HWND editor, HWND owner) noexcept;
extern "C" int weasel_preview_update(void* handle,
                                     const char* yaml,
                                     const char* preset,
                                     const char* const* keys,
                                     const char* const* values,
                                     size_t count,
                                     uint32_t* resolved,
                                     size_t capacity) noexcept;
extern "C" int weasel_preview_update_style(void* handle,
                                           const char* yaml,
                                           const char* preset,
                                           const char* const* keys,
                                           const char* const* values,
                                           size_t count,
                                           uint32_t* resolved,
                                           size_t capacity) noexcept;
extern "C" void weasel_preview_destroy(void* handle) noexcept;
extern "C" int weasel_preview_pick_color(uint32_t* result) noexcept;