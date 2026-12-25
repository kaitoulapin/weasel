#include "VerticalLayout.h"
#include <algorithm>

import weasel.geometry;

using namespace weasel;

void weasel::VerticalLayout::DoLayout() {
  int width = 0, height = real_margin_y;

  int base_offset = _CalcMarkMetrics(false);

  // Same style-owned baseline as horizontal candidates. Explicit user line
  // spacing retains the existing per-role alignment and overhang behavior.
  const bool auto_line_box = uses_automatic_line_box(_style);
  // calc page indicator
  int pgw = 0, pgh = 0;
  _CalcPageIndicator(false, pgw, pgh);

  /*  preedit and auxiliary rectangle calc start */

  /* Preedit */
  if (!IsInlinePreedit() && !_context.preedit.str.empty()) {
    _LayoutInlineRect(_preeditSize, false, true, pgw, pgh, real_margin_x, width,
                      height, _preeditRect);
    ::OffsetRect(&_preeditRect, offsetX, offsetY);
  }

  /* Auxiliary */
  if (!_context.aux.str.empty()) {
    _LayoutInlineRect(_auxSize, false, false, pgw, pgh, real_margin_x, width,
                      height, _auxiliaryRect);
    ::OffsetRect(&_auxiliaryRect, offsetX, offsetY);
  }
  /*  preedit and auxiliary rectangle calc end */

  /* Candidates */
  // Reserve a column once, rather than inserting space into each grapheme.
  // The renderer and hit geometry still receive the original text extents.
  const int min_text_width =
      auto_line_box && candidates_count && textFontValid
          ? _metrics.minimum_column_width(text_role::candidate)
          : 0;
  const int min_comment_width =
      auto_line_box && candidates_count && cmtFontValid &&
              (_style.comment_text_color & 0xff000000 ||
               _style.hilited_comment_text_color & 0xff000000) &&
              std::ranges::any_of(
                  comments,
                  [](const Text& comment) { return !comment.str.empty(); })
          ? _metrics.minimum_column_width(text_role::comment)
          : 0;
  const auto options = placement_options(width, height, base_offset,
                                         min_text_width, min_comment_width);
  auto placement = place_candidates(options, placement_kind::vertical);
  width = placement.extent.width;
  height = placement.extent.height;

  /* Trim trailing spacing only when preedit or auxiliary text added it. */
  if (candidates_count == 0 &&
      ((!IsInlinePreedit() && !_context.preedit.str.empty()) ||
       !_context.aux.str.empty()))
    height -= _style.spacing;

  height += real_margin_y;

  if (candidates_count) {
    width = max_value(width, _style.min_width);
    height = max_value(height, _style.min_height);
  }
  _UpdateStatusIconLayout(width, height);
  layout_data::finish_vertical(placement, width, options);
  apply_placement(placement);

  set_size(_contentSize, width + offsetX * 2, height + offsetY * 2);

  /* Highlighted Candidate */

  _highlightRect = _candidateRects[id];
  layout_page_buttons(false, pgw, pgh);

  // Precompute preedit sub-rectangles
  _PrecomputePreeditRects(_preeditRect, _context.preedit, _preeditBeforeRect,
                          _preeditHiliteRect, _preeditAfterRect);

  // Precompute auxiliary sub-rectangles
  _PrecomputePreeditRects(_auxiliaryRect, _context.aux, _auxBeforeRect,
                          _auxHiliteRect, _auxAfterRect);

  // calc roundings start
  ::SetRect(&_contentRect, 0, 0, _contentSize.cx, _contentSize.cy);
  // background rect prepare for hemispherical calculation
  _bgRect = _contentRect;
  deflate_rect(_bgRect, offsetX + 1, offsetY + 1);

  _PrepareRoundInfo(placement);

  // truely draw content size calculation
  deflate_rect(_contentRect, offsetX, offsetY);
}
