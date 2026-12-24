#pragma once

#include <windows.h>
#include <cstdint>
#include <rust/cxx.h>

namespace weasel::native_setup {
std::int32_t is_admin() noexcept;
std::int32_t elevate(rust::Slice<const std::uint16_t> arguments) noexcept;
std::int32_t register_profile(std::uint16_t language,
                              bool installing,
                              bool clean_legacy) noexcept;
std::uint16_t saved_language() noexcept;
std::int32_t desktop_status_code() noexcept;
std::int32_t start_desktop_server(
    rust::Slice<const std::uint16_t> root) noexcept;
}  // namespace weasel::native_setup
