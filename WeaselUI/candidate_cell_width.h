#pragma once

#include <dwrite.h>
#include <optional>
#include <string_view>

namespace weasel {
// Reserve a style-owned width for East Asian full-width graphemes and emoji.
// The result never changes the actual glyphs or their advances; it is the
// candidate block's minimum extent. Multi-line and over-wide layouts retain
// their natural dimensions.
[[nodiscard]] std::optional<int> candidate_cell_width(
    std::wstring_view text,
    IDWriteTextLayout& layout,
    const DWRITE_TEXT_METRICS& metrics,
    float font_size,
    int max_width);
}  // namespace weasel
