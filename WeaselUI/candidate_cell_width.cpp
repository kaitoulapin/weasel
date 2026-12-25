#include "candidate_cell_width.h"

#include <icu.h>
#include <algorithm>
#include <cmath>
#include <limits>
#include <memory>
#include <string>
#include <vector>

namespace weasel {
namespace {
// At 16pt, common emoji fallback advances reach about 1.4em even though
// ordinary Han glyphs advance by 1em. Reserve that space from the style once,
// with a small allowance for raster rounding. Exceptional glyphs may overflow
// the nominal cell and retain their natural extent rather than being clipped.
constexpr double cell_width_em = 1.45;
constexpr wchar_t last_ascii_codepoint = L'\x7f';

bool uses_full_width_cell(std::u16string_view grapheme) {
  int32_t index = 0;
  UChar32 base = 0;
  U16_NEXT(grapheme.data(), index, static_cast<int32_t>(grapheme.size()), base);
  const auto category = u_charType(base);
  if (category == U_NON_SPACING_MARK || category == U_ENCLOSING_MARK ||
      category == U_COMBINING_SPACING_MARK || category == U_CONTROL_CHAR ||
      category == U_FORMAT_CHAR) {
    return false;
  }
  const auto east_asian_width =
      u_getIntPropertyValue(base, UCHAR_EAST_ASIAN_WIDTH);
  if (east_asian_width == U_EA_WIDE || east_asian_width == U_EA_FULLWIDTH ||
      u_hasBinaryProperty(base, UCHAR_EMOJI_PRESENTATION)) {
    return true;
  }
  // Text-default emoji only occupy a cell when explicitly presented as emoji,
  // part of a joiner sequence, or combined into a keycap. Ordinary ASCII
  // digits, symbols and text-presentation characters remain proportional.
  return u_hasBinaryProperty(base, UCHAR_EMOJI) &&
         (grapheme.contains(u'\ufe0f') || grapheme.contains(u'\u20e3') ||
          grapheme.contains(u'\u200d'));
}
}  // namespace

std::optional<int> candidate_cell_width(std::wstring_view text,
                                        IDWriteTextLayout& layout,
                                        const DWRITE_TEXT_METRICS& metrics,
                                        float font_size,
                                        int max_width) {
  // ASCII and wrapped text are deliberately left on the old path. The latter
  // must retain DirectWrite's line breaks and height exactly.
  if (text.empty() || metrics.lineCount != 1 ||
      text.size() >
          static_cast<std::size_t>((std::numeric_limits<int32_t>::max)()) ||
      std::ranges::all_of(
          text, [](wchar_t ch) { return ch <= last_ascii_codepoint; })) {
    return std::nullopt;
  }

  const double cell_width =
      std::ceil(static_cast<double>(font_size) * cell_width_em);
  if (max_width > 0 && cell_width > max_width) {
    return std::nullopt;
  }

  // Windows wchar_t is UTF-16; copy into ICU's char16_t representation rather
  // than aliasing unrelated pointer types. The break iterator borrows it.
  static_assert(sizeof(wchar_t) == sizeof(char16_t));
  const std::u16string utf16(text.begin(), text.end());
  const std::u16string_view view(utf16);
  // A single Unicode scalar is already a complete grapheme. Avoid creating a
  // break iterator and requesting cluster metrics for the common short case.
  if (view.size() == 1 || (view.size() == 2 && U16_IS_LEAD(view.front()) &&
                           U16_IS_TRAIL(view.back()))) {
    if (uses_full_width_cell(view) &&
        metrics.widthIncludingTrailingWhitespace < cell_width &&
        cell_width <= (std::numeric_limits<int>::max)()) {
      return static_cast<int>(cell_width);
    }
    return std::nullopt;
  }

  UErrorCode error = U_ZERO_ERROR;
  const std::unique_ptr<UBreakIterator, decltype(&ubrk_close)> breaks(
      ubrk_open(UBRK_CHARACTER, "root", utf16.data(),
                static_cast<int32_t>(utf16.size()), &error),
      &ubrk_close);
  if (U_FAILURE(error) || !breaks) {
    return std::nullopt;
  }

  // DirectWrite clusters provide the real advances, including ligatures,
  // kerning and fallback. One Unicode grapheme can span several clusters;
  // reserve it once, and do not split a shaped cluster across graphemes.
  std::vector<DWRITE_CLUSTER_METRICS> clusters(text.size());
  UINT32 count = 0;
  if (FAILED(layout.GetClusterMetrics(
          clusters.data(), static_cast<UINT32>(clusters.size()), &count))) {
    return std::nullopt;
  }
  clusters.resize(count);
  auto cluster = clusters.cbegin();
  int32_t position = 0;
  double width = 0;
  bool reserved = false;
  for (int32_t first = ubrk_first(breaks.get()), last = ubrk_next(breaks.get());
       last != UBRK_DONE; first = last, last = ubrk_next(breaks.get())) {
    const bool aligned = position == first;
    double advance = 0;
    while (position < last && cluster != clusters.cend()) {
      advance += cluster->width;
      position += cluster->length;
      ++cluster;
    }
    if (aligned && position == last &&
        uses_full_width_cell(
            view.substr(static_cast<std::size_t>(first),
                        static_cast<std::size_t>(last - first)))) {
      width += (std::max)(cell_width, advance);
      reserved = reserved || advance < cell_width;
    } else {
      width += advance;
    }
  }
  if (!reserved || cluster != clusters.cend() ||
      position != static_cast<int32_t>(text.size())) {
    return std::nullopt;
  }
  // Never narrow the original layout, change explicit wrapping, or force an
  // oversized candidate into a fixed cell.
  const double extent = std::ceil((
      std::max)(width,
                static_cast<double>(metrics.widthIncludingTrailingWhitespace)));
  if ((max_width > 0 && extent > max_width) ||
      extent > (std::numeric_limits<int>::max)()) {
    return std::nullopt;
  }
  return static_cast<int>(extent);
}
}  // namespace weasel
