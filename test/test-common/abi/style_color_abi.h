#pragma once

#include <cstddef>
#include <cstdint>

// Legacy color parser, used only by the C++ comparison fixture.
extern "C" std::uint8_t weasel_style_parse_color(const std::uint8_t* data,
                                                 std::size_t size,
                                                 std::int32_t format,
                                                 std::uint32_t* result);
