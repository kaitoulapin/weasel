#include "VHorizontalLayout.h"

import weasel.geometry;

using namespace weasel;

void VHorizontalLayout::DoLayout() {
  if (_style.vertical_text_with_wrap) {
    DoLayoutWithWrap();
    return;
  }

  int height = offsetY, width = offsetX + real_margin_x;
  int h = offsetY + real_margin_y;

  int base_offset = _CalcMarkMetrics(true);

  // calc page indicator
  int pgw = 0, pgh = 0;
  _CalcPageIndicator(true, pgw, pgh);

  /* Preedit */
  if (!IsInlinePreedit() && !_context.preedit.str.empty()) {
    _LayoutInlineRect(_preeditSize, true, true, pgw, pgh, h, width, height,
                      _preeditRect);
  }

  /* Auxiliary */
  if (!_context.aux.str.empty()) {
    _LayoutInlineRect(_auxSize, true, false, pgw, pgh, h, width, height,
                      _auxiliaryRect);
  }
  auto placement =
      place_candidates(placement_options(width, height, base_offset),
                       placement_kind::vertical_text);
  width = placement.extent.width;
  height = placement.extent.height;
  if (!candidates_count)
    width -= _style.spacing;
  relocate_vertical_text_header(placement);

  height += real_margin_y;

  if (candidates_count) {
    width = max_value(width, _style.min_width);
    height = max_value(height, _style.min_height);
  }
  _UpdateStatusIconLayout(width, height);
  layout_data::finish_vertical_text(placement, height, real_margin_y);
  apply_placement(placement);

  _highlightRect = _candidateRects[id];
  set_size(_contentSize, width + offsetX, height + offsetY);

  // calc page indicator
  layout_page_buttons(true, pgw, pgh);

  ::SetRect(&_contentRect, 0, 0, _contentSize.cx, _contentSize.cy);
  // background rect prepare for hemispherical calculation
  _bgRect = _contentRect;
  deflate_rect(_bgRect, offsetX + 1, offsetY + 1);

  // Precompute preedit sub-rectangles
  _PrecomputePreeditRects(_preeditRect, _context.preedit, _preeditBeforeRect,
                          _preeditHiliteRect, _preeditAfterRect);

  // Precompute auxiliary sub-rectangles
  _PrecomputePreeditRects(_auxiliaryRect, _context.aux, _auxBeforeRect,
                          _auxHiliteRect, _auxAfterRect);

  // prepare round info
  _PrepareRoundInfo(placement);

  // truely draw content size calculation
  deflate_rect(_contentRect, offsetX, offsetY);
}

void VHorizontalLayout::DoLayoutWithWrap() {
  int height = offsetY, width = offsetX + real_margin_x;
  int h = offsetY + real_margin_y;

  const int base_offset = _CalcMarkMetrics(true);
  int pgw = 0, pgh = 0;
  _CalcPageIndicator(true, pgw, pgh);
  if (!IsInlinePreedit() && !_context.preedit.str.empty())
    _LayoutInlineRect(_preeditSize, true, true, pgw, pgh, h, width, height,
                      _preeditRect);
  if (!_context.aux.str.empty())
    _LayoutInlineRect(_auxSize, true, false, pgw, pgh, h, width, height,
                      _auxiliaryRect);
  auto placement =
      place_candidates(placement_options(width, height, base_offset),
                       placement_kind::vertical_text);
  if (candidates_count) {
    width = placement.extent.width;
    height = placement.extent.height;
  } else {
    width -= _style.spacing + offsetX;
  }
  relocate_vertical_text_header(placement);
  apply_placement(placement);

  width += real_margin_x;
  height += real_margin_y;
  if (candidates_count) {
    width = max_value(width, _style.min_width);
    height = max_value(height, _style.min_height);
  }
  _highlightRect = _candidateRects[id];
  _UpdateStatusIconLayout(width, height);
  set_size(_contentSize, width + 2 * offsetX, height + offsetY);
  ::SetRect(&_contentRect, 0, 0, _contentSize.cx, _contentSize.cy);

  // calc page indicator
  layout_page_buttons(true, pgw, pgh);

  // prepare temp rect _bgRect for roundinfo calculation
  _bgRect = _contentRect;
  deflate_rect(_bgRect, offsetX + 1, offsetY + 1);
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
