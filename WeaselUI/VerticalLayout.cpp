#include "VerticalLayout.h"
#include <algorithm>

import weasel.geometry;

using namespace weasel;

void weasel::VerticalLayout::DoLayout() {
  const int space = _style.hilite_spacing;
  int width = 0, height = real_margin_y;

  int base_offset = _CalcMarkMetrics(false);

  // Same style-owned baseline as horizontal candidates. Explicit user line
  // spacing retains the existing per-role alignment and overhang behavior.
  const bool auto_line_box = uses_automatic_line_box(_style);
  const auto line_box =
      shared_line_box(_candidateLabelLineMetrics, _candidateTextLineMetrics,
                      _candidateCommentLineMetrics);
  const auto role_offset = [&](text_line_metrics role) {
    return auto_line_box ? line_box.baseline - role.baseline : 0;
  };

  // calc page indicator
  int pgw = 0, pgh = 0;
  _CalcPageIndicator(false, pgw, pgh);

  /*  preedit and auxiliary rectangle calc start */
  SIZE size{};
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
  int comment_shift_width = 0; /* distance to the left of the candidate text */
  int max_candidate_width = 0; /* label + text */
  int max_comment_width = 0;   /* comment, or none */
  for (auto i = 0; i < candidates_count && i < max_candidate_count; ++i) {
    if (i > 0)
      height += _style.candidate_spacing;

    int w = real_margin_x + base_offset;
    int h = auto_line_box ? line_box.height : 0;
    int candidate_width = base_offset, comment_width = 0;
    /* Label */
    const auto& labelSize = _candidateLabelSizes[i];
    const int label_offset = role_offset(_candidateLabelLineMetrics);
    ::SetRect(&_candidateLabelRects[i], w, height + label_offset,
              w + labelSize.cx, height + label_offset + labelSize.cy);
    ::OffsetRect(&_candidateLabelRects[i], offsetX, offsetY);
    w += (labelSize.cx + space) * labelFontValid;
    h = max_value(h, label_offset + labelSize.cy);
    candidate_width += (labelSize.cx + space) * labelFontValid;

    /* Text */
    const auto& textSize = _candidateTextSizes[i];
    const int text_offset = role_offset(_candidateTextLineMetrics);
    ::SetRect(&_candidateTextRects[i], w, height + text_offset, w + textSize.cx,
              height + text_offset + textSize.cy);
    ::OffsetRect(&_candidateTextRects[i], offsetX, offsetY);
    const int text_column_width =
        (std::max)(static_cast<int>(textSize.cx), min_text_width) *
        textFontValid;
    w += text_column_width;
    h = max_value(h, text_offset + textSize.cy);
    candidate_width += text_column_width;
    max_candidate_width = max_value(max_candidate_width, candidate_width);

    /* Comment */
    bool cmtFontNotTrans =
        (i == id && (_style.hilited_comment_text_color & 0xff000000)) ||
        (i != id && (_style.comment_text_color & 0xff000000));
    if (!comments.at(i).str.empty() && cmtFontValid && cmtFontNotTrans) {
      w += space;
      comment_shift_width = max_value(comment_shift_width, w);

      const auto& commentSize = _candidateCommentSizes[i];
      const int comment_offset = role_offset(_candidateCommentLineMetrics);
      ::SetRect(&_candidateCommentRects[i], 0, height + comment_offset,
                commentSize.cx, height + comment_offset + commentSize.cy);
      ::OffsetRect(&_candidateCommentRects[i], offsetX, offsetY);
      const int comment_column_width =
          (std::max)(static_cast<int>(commentSize.cx), min_comment_width) *
          cmtFontValid;
      w += comment_column_width;
      h = max_value(h, comment_offset + commentSize.cy);
      comment_width += comment_column_width;
      max_comment_width = max_value(max_comment_width, comment_width);
    }
    if (!auto_line_box && _style.align_type != UIStyle::ALIGN_TOP) {
      int ol = 0, ot = 0, oc = 0;
      if (_style.align_type == UIStyle::ALIGN_CENTER) {
        ol = (h - rect_height(_candidateLabelRects[i])) / 2;
        ot = (h - rect_height(_candidateTextRects[i])) / 2;
        oc = (h - rect_height(_candidateCommentRects[i])) / 2;
      } else if (_style.align_type == UIStyle::ALIGN_BOTTOM) {
        ol = (h - rect_height(_candidateLabelRects[i]));
        ot = (h - rect_height(_candidateTextRects[i]));
        oc = (h - rect_height(_candidateCommentRects[i]));
      }
      ::OffsetRect(&_candidateLabelRects[i], 0, ol);
      ::OffsetRect(&_candidateTextRects[i], 0, ot);
      ::OffsetRect(&_candidateCommentRects[i], 0, oc);
    }

    if (auto_line_box) {
      // Wrapped text may extend the row, preserving its first-line baseline.
      ::SetRect(&_candidateRects[i], real_margin_x + offsetX, height + offsetY,
                width - real_margin_x + offsetX, height + offsetY + h);
    } else {
      int hlTop = _candidateTextRects[i].top;
      int hlBot = _candidateTextRects[i].bottom;
      if (rect_height(_candidateLabelRects[i]) > 0) {
        hlTop = min_value(_candidateLabelRects[i].top, hlTop);
        hlBot = max_value(_candidateLabelRects[i].bottom,
                          _candidateTextRects[i].bottom);
      }
      if (rect_height(_candidateCommentRects[i]) > 0) {
        hlTop = min_value(hlTop, _candidateCommentRects[i].top);
        hlBot = max_value(hlBot, _candidateCommentRects[i].bottom);
      }
      ::SetRect(&_candidateRects[i], real_margin_x + offsetX, hlTop,
                width - real_margin_x + offsetX, hlBot);
    }

    width = max_value(width, w);
    height += h;
  }
  /* comments are left-aligned to the right of the longest candidate who has a
   * comment */
  int max_content_width =
      max_value(max_candidate_width, comment_shift_width + max_comment_width);
  width = max_value(width, max_content_width + 2 * real_margin_x);

  /* Align comments */
  for (auto i = 0; i < candidates_count && i < max_candidate_count; ++i) {
    ::OffsetRect(&_candidateCommentRects[i],
                 real_margin_x + comment_shift_width, 0);
    if (auto_line_box) {
      // Preserve the reserved vertical extent that was computed above.
      _candidateRects[i].left = real_margin_x + offsetX;
      _candidateRects[i].right = width - real_margin_x + offsetX;
      continue;
    }
    int hlTop = _candidateTextRects[i].top;
    int hlBot = _candidateTextRects[i].bottom;
    if (rect_height(_candidateLabelRects[i]) > 0) {
      hlTop = min_value(_candidateLabelRects[i].top, hlTop);
      hlBot = max_value(_candidateLabelRects[i].bottom,
                        _candidateTextRects[i].bottom);
    }
    if (rect_height(_candidateCommentRects[i]) > 0) {
      hlTop = min_value(hlTop, _candidateCommentRects[i].top);
      hlBot = max_value(hlBot, _candidateCommentRects[i].bottom);
    }

    ::SetRect(&_candidateRects[i], real_margin_x + offsetX, hlTop,
              width - real_margin_x + offsetX, hlBot);
  }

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
  _UpdateStatusIconLayout(&width, &height);
  // candidate rectangle always align to right side, margin_x to the right edge
  for (auto i = 0; i < candidates_count && i < max_candidate_count; ++i) {
    int right = max_value(
        _candidateRects[i].right,
        _candidateRects[i].left - real_margin_x + width - real_margin_x);
    ::OffsetRect(&_candidateCommentRects[i], right - _candidateRects[i].right,
                 0);
    _candidateRects[i].right = right;
  }

  set_size(_contentSize, width + offsetX * 2, height + offsetY * 2);

  /* Highlighted Candidate */

  _highlightRect = _candidateRects[id];
  if (_pageEnabled && candidates_count && !_style.inline_preedit) {
    int _prex = _contentSize.cx - offsetX - real_margin_x +
                _style.hilite_padding_x - pgw;
    int _prey =
        (_preeditRect.top + _preeditRect.bottom) / 2 - _pagePrevSize.cy / 2;
    ::SetRect(&_prePageRect, _prex, _prey, _prex + _pagePrevSize.cx,
              _prey + _pagePrevSize.cy);
    ::SetRect(&_nextPageRect, _prePageRect.right + _style.hilite_spacing, _prey,
              _prePageRect.right + _style.hilite_spacing + _pageNextSize.cx,
              _prey + _pageNextSize.cy);
    if (ShouldDisplayStatusIcon()) {
      ::OffsetRect(&_prePageRect, -status_icon_size, 0);
      ::OffsetRect(&_nextPageRect, -status_icon_size, 0);
    }
  }

  // Precompute preedit sub-rectangles
  _PrecomputePreeditRects(_preeditRect, _context.preedit, _preeditBeforeRect,
                          _preeditHiliteRect, _preeditAfterRect);

  // Precompute auxiliary sub-rectangles
  _PrecomputePreeditRects(_auxiliaryRect, _context.aux, _auxBeforeRect,
                          _auxHiliteRect, _auxAfterRect);

  if (_style.vertical_right_to_left) {
    for (auto i = 0; i < candidates_count && i < max_candidate_count; ++i) {
      size_t left = _candidateRects[i].left;
      size_t right = _candidateRects[i].right;
      auto& labelRect = _candidateLabelRects[i];
      auto& textRect = _candidateTextRects[i];
      auto& commentRect = _candidateCommentRects[i];
      ::OffsetRect(&labelRect, right - labelRect.right, 0);
      ::OffsetRect(&textRect, labelRect.left - _style.spacing - textRect.right,
                   0);
      ::OffsetRect(&commentRect, left - commentRect.left, 0);
    }
  }
  // calc roundings start
  ::SetRect(&_contentRect, 0, 0, _contentSize.cx, _contentSize.cy);
  // background rect prepare for hemispherical calculation
  _bgRect = _contentRect;
  deflate_rect(_bgRect, offsetX + 1, offsetY + 1);

  _PrepareRoundInfo();

  // truely draw content size calculation
  deflate_rect(_contentRect, offsetX, offsetY);
}
