#include "HorizontalLayout.h"

import weasel.geometry;

using namespace weasel;

void HorizontalLayout::DoLayout() {
  int width = offsetX + real_margin_x, height = offsetY + real_margin_y;
  int w = offsetX + real_margin_x;

  /* calc mark_text sizes */
  int base_offset = _CalcMarkMetrics(false);

  // calc page indicator
  int pgw = 0, pgh = 0;
  _CalcPageIndicator(false, pgw, pgh);

  /* Preedit */
  if (!IsInlinePreedit() && !_context.preedit.str.empty()) {
    _LayoutInlineRect(_preeditSize, false, true, pgw, pgh, w, width, height,
                      _preeditRect);
  }

  /* Auxiliary */
  if (!_context.aux.str.empty()) {
    _LayoutInlineRect(_auxSize, false, false, pgw, pgh, w, width, height,
                      _auxiliaryRect);
  }

  auto placement =
      place_candidates(placement_options(width, height, base_offset),
                       placement_kind::horizontal);
  if (candidates_count) {
    width = placement.extent.width;
    height = placement.extent.height;
  } else {
    // Only laid-out preedit or auxiliary text contributes trailing spacing.
    if ((!IsInlinePreedit() && !_context.preedit.str.empty()) ||
        !_context.aux.str.empty())
      height -= _style.spacing;
    height -= offsetY;
    width += _style.hilite_spacing + _style.border;
  }

  width += real_margin_x;
  height += real_margin_y;
  if (candidates_count) {
    width = max_value(width, _style.min_width);
    height = max_value(height, _style.min_height);
  }
  layout_data::finish_horizontal(placement, width, real_margin_x);
  apply_placement(placement);
  _highlightRect = _candidateRects[id];
  _UpdateStatusIconLayout(width, height);
  set_size(_contentSize, width + offsetX, height + 2 * offsetY);
  ::SetRect(&_contentRect, 0, 0, _contentSize.cx, _contentSize.cy);

  // calc page indicator
  layout_page_buttons(false, pgw, pgh);

  // prepare temp rect _bgRect for roundinfo calculation
  _bgRect = _contentRect;
  deflate_rect(_bgRect, offsetX + 1, offsetY + 1);
  // prepare round info for single row status, only for single row situation
  _PrepareRoundInfo(placement);

  // Precompute preedit sub-rectangles
  _PrecomputePreeditRects(_preeditRect, _context.preedit, _preeditBeforeRect,
                          _preeditHiliteRect, _preeditAfterRect);

  // Precompute auxiliary sub-rectangles
  _PrecomputePreeditRects(_auxiliaryRect, _context.aux, _auxBeforeRect,
                          _auxHiliteRect, _auxAfterRect);

  // truely draw content size calculation
  deflate_rect(_contentRect, offsetX, offsetY);
}
