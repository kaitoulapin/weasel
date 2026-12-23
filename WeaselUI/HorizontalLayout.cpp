#include "HorizontalLayout.h"
#include <vector>

import weasel.geometry;

using namespace weasel;

void HorizontalLayout::DoLayout() {
  int width = offsetX + real_margin_x, height = offsetY + real_margin_y;
  int w = offsetX + real_margin_x;

  /* calc mark_text sizes */
  int base_offset = _CalcMarkMetrics(false);

  // Explicit linespacing/baseline keeps the legacy per-role alignment.
  const bool auto_line_box = !(_style.linespacing && _style.baseline);
  const int shared_baseline = auto_line_box
                                  ? MAX(_candidateLabelLineMetrics.baseline,
                                        _candidateTextLineMetrics.baseline,
                                        _candidateCommentLineMetrics.baseline)
                                  : 0;
  const int label_below =
      _candidateLabelLineMetrics.height - _candidateLabelLineMetrics.baseline;
  const int text_below =
      _candidateTextLineMetrics.height - _candidateTextLineMetrics.baseline;
  const int comment_below = _candidateCommentLineMetrics.height -
                            _candidateCommentLineMetrics.baseline;
  const int shared_below =
      auto_line_box ? MAX(label_below, text_below, comment_below) : 0;
  const int stable_row_height = shared_baseline + shared_below;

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

  int row_cnt = 0;
  int max_width_of_rows = 0;
  std::vector<int> height_of_rows(candidates_count);
  std::vector<int> row_of_candidate(candidates_count);
  std::vector<int> mintop_of_rows(candidates_count);
  std::vector<int> blocktop_of_rows(candidates_count, INT_MAX);
  std::vector<int> blockbottom_of_rows(candidates_count);
  // only when there are candidates
  if (candidates_count) {
    w = offsetX + real_margin_x;
    for (auto i = 0; i < candidates_count && i < MAX_CANDIDATES_COUNT; ++i) {
      int current_cand_width = 0;
      if (i > 0)
        w += _style.candidate_spacing;
      // Opt in to fixed mark space; otherwise preserve the original layout.
      const int mark_offset =
          (_style.reserve_mark_space || i == id) ? base_offset : 0;
      w += mark_offset;
      /* Label */
      const auto& labelSize = _candidateLabelSizes[i];
      const int label_top =
          auto_line_box
              ? height + shared_baseline - _candidateLabelLineMetrics.baseline
              : height;
      ::SetRect(&_candidateLabelRects[i], w, label_top, w + labelSize.cx,
                label_top + labelSize.cy);
      w += labelSize.cx;
      current_cand_width += labelSize.cx;

      /* Text */
      w += _style.hilite_spacing;
      const auto& textSize = _candidateTextSizes[i];
      const int text_top =
          auto_line_box
              ? height + shared_baseline - _candidateTextLineMetrics.baseline
              : height;
      ::SetRect(&_candidateTextRects[i], w, text_top, w + textSize.cx,
                text_top + textSize.cy);
      w += textSize.cx;
      current_cand_width += (textSize.cx + _style.hilite_spacing);

      /* Comment */
      bool cmtFontNotTrans =
          (i == id && (_style.hilited_comment_text_color & 0xff000000)) ||
          (i != id && (_style.comment_text_color & 0xff000000));
      if (!comments.at(i).str.empty() && cmtFontValid && cmtFontNotTrans) {
        const auto& commentSize = _candidateCommentSizes[i];
        w += _style.hilite_spacing;
        const int comment_top = auto_line_box
                                    ? height + shared_baseline -
                                          _candidateCommentLineMetrics.baseline
                                    : height;
        ::SetRect(&_candidateCommentRects[i], w, comment_top,
                  w + commentSize.cx, comment_top + commentSize.cy);
        w += commentSize.cx;
        current_cand_width += (commentSize.cx + _style.hilite_spacing);
      } else /* Used for highlighted candidate calculation below */ {
        const int comment_top = auto_line_box
                                    ? height + shared_baseline -
                                          _candidateCommentLineMetrics.baseline
                                    : height;
        ::SetRect(
            &_candidateCommentRects[i], w, comment_top, w,
            comment_top + (auto_line_box ? _candidateCommentLineMetrics.height
                                         : textSize.cy));
      }

      int base_left = _candidateLabelRects[i].left - mark_offset;
      // if not the first candidate of current row, and current candidate's
      // right > _style.max_width
      if (_style.max_width > 0 && (base_left > real_margin_x + offsetX) &&
          (_candidateCommentRects[i].right - offsetX + real_margin_x >
           _style.max_width)) {
        // max_width_of_rows current row
        max_width_of_rows =
            MAX(max_width_of_rows, _candidateCommentRects[i - 1].right);
        w = offsetX + real_margin_x + mark_offset;
        int ofx = w - _candidateLabelRects[i].left;
        int ofy = height_of_rows[row_cnt] + _style.candidate_spacing;
        // offset rects to next row
        ::OffsetRect(&_candidateLabelRects[i], ofx, ofy);
        ::OffsetRect(&_candidateTextRects[i], ofx, ofy);
        ::OffsetRect(&_candidateCommentRects[i], ofx, ofy);
        // max width of next row, if it's the last candidate, make sure
        // max_width_of_rows calc right
        max_width_of_rows =
            MAX(max_width_of_rows, _candidateCommentRects[i].right);
        mintop_of_rows[row_cnt] = height;
        height += ofy;
        // re calc rect position, decrease offsetX for origin
        w += current_cand_width;
        row_cnt++;
      } else
        max_width_of_rows = MAX(max_width_of_rows, w);
      // calculate height of current row is the max of three rects
      mintop_of_rows[row_cnt] = height;
      height_of_rows[row_cnt] =
          MAX(height_of_rows[row_cnt], stable_row_height,
              _candidateLabelRects[i].bottom - mintop_of_rows[row_cnt],
              _candidateTextRects[i].bottom - mintop_of_rows[row_cnt],
              _candidateCommentRects[i].bottom - mintop_of_rows[row_cnt]);
      // set row info of current candidate
      row_of_candidate[i] = row_cnt;
    }

    // Align a whole row once; aligning each candidate by its own height would
    // move shorter, wrapped candidates off the shared baseline.
    for (auto i = 0; i < candidates_count && i < MAX_CANDIDATES_COUNT; ++i) {
      const int row = row_of_candidate[i];
      blocktop_of_rows[row] =
          MIN(blocktop_of_rows[row], _candidateLabelRects[i].top,
              _candidateTextRects[i].top, _candidateCommentRects[i].top);
      blockbottom_of_rows[row] =
          MAX(blockbottom_of_rows[row], _candidateLabelRects[i].bottom,
              _candidateTextRects[i].bottom, _candidateCommentRects[i].bottom);
    }

    // reposition for alignment, exp when rect height not equal to
    // height_of_rows
    for (auto i = 0; i < candidates_count && i < MAX_CANDIDATES_COUNT; ++i) {
      const int mark_offset =
          (_style.reserve_mark_space || i == id) ? base_offset : 0;
      int base_left = _candidateLabelRects[i].left - mark_offset;
      const int height_of_current_raw = height_of_rows[row_of_candidate[i]];
      ::SetRect(&_candidateRects[i], base_left,
                mintop_of_rows[row_of_candidate[i]],
                _candidateCommentRects[i].right,
                mintop_of_rows[row_of_candidate[i]] + height_of_current_raw);
      if (auto_line_box) {
        // All roles and candidates in a row share the style baseline.
        // Alignment moves the whole row group once instead of re-centering
        // each font.
        int shift = 0;
        const int row = row_of_candidate[i];
        const int block_height =
            blockbottom_of_rows[row] - blocktop_of_rows[row];
        if (_style.align_type == UIStyle::ALIGN_CENTER)
          shift = (height_of_current_raw - block_height) / 2;
        else if (_style.align_type == UIStyle::ALIGN_BOTTOM)
          shift = height_of_current_raw - block_height;
        if (shift) {
          ::OffsetRect(&_candidateLabelRects[i], 0, shift);
          ::OffsetRect(&_candidateTextRects[i], 0, shift);
          ::OffsetRect(&_candidateCommentRects[i], 0, shift);
        }
      } else if (_style.align_type != UIStyle::ALIGN_TOP) {
        int ol = 0, ot = 0, oc = 0;
        if (_style.align_type == UIStyle::ALIGN_CENTER) {
          ol = (height_of_current_raw - rect_height(_candidateLabelRects[i])) /
               2;
          ot =
              (height_of_current_raw - rect_height(_candidateTextRects[i])) / 2;
          oc =
              (height_of_current_raw - rect_height(_candidateCommentRects[i])) /
              2;
        } else if (_style.align_type == UIStyle::ALIGN_BOTTOM) {
          ol = (height_of_current_raw - rect_height(_candidateLabelRects[i]));
          ot = (height_of_current_raw - rect_height(_candidateTextRects[i]));
          oc = (height_of_current_raw - rect_height(_candidateCommentRects[i]));
        }
        ::OffsetRect(&_candidateLabelRects[i], 0, ol);
        ::OffsetRect(&_candidateTextRects[i], 0, ot);
        ::OffsetRect(&_candidateCommentRects[i], 0, oc);
      }
    }
    height = mintop_of_rows[row_cnt] + height_of_rows[row_cnt] - offsetY;
    width = MAX(width, max_width_of_rows);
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
    width = MAX(width, _style.min_width);
    height = MAX(height, _style.min_height);
  }
  if (candidates_count) {
    for (auto i = 0; i < candidates_count && i < MAX_CANDIDATES_COUNT; ++i) {
      // make rightest candidate's rect right the same for better look
      if ((i < candidates_count - 1 &&
           row_of_candidate[i] < row_of_candidate[i + 1]) ||
          (i == candidates_count - 1))
        _candidateRects[i].right = width - real_margin_x;
    }
  }
  _highlightRect = _candidateRects[id];
  _UpdateStatusIconLayout(&width, &height);
  set_size(_contentSize, width + offsetX, height + 2 * offsetY);
  ::SetRect(&_contentRect, 0, 0, _contentSize.cx, _contentSize.cy);

  // calc page indicator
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
      ::OffsetRect(&_prePageRect, -STATUS_ICON_SIZE, 0);
      ::OffsetRect(&_nextPageRect, -STATUS_ICON_SIZE, 0);
    }
  }

  // prepare temp rect _bgRect for roundinfo calculation
  _bgRect = _contentRect;
  deflate_rect(_bgRect, offsetX + 1, offsetY + 1);
  // prepare round info for single row status, only for single row situation
  _PrepareRoundInfo();
  // readjust for multi rows
  if (row_cnt)  // row_cnt > 0, at least 2 candidates
  {
    _roundInfo[0].IsBottomLeftNeedToRound = !_roundInfo[0].Hemispherical;
    _roundInfo[candidates_count - 1].IsTopRightNeedToRound =
        !_roundInfo[candidates_count - 1].Hemispherical;
    for (auto i = 1; i < candidates_count; i++) {
      if (_roundInfo[i].Hemispherical) {
        if (row_of_candidate[i - 1] == row_of_candidate[i] - 1) {
          if (row_of_candidate[i] == row_cnt)
            _roundInfo[i].IsBottomLeftNeedToRound = true;
          if (row_of_candidate[i - 1] == 0)
            _roundInfo[i - 1].IsTopRightNeedToRound =
                _style.inline_preedit || !_roundInfo[i - 1].Hemispherical;
          else
            _roundInfo[i - 1].IsTopRightNeedToRound =
                !_roundInfo[i - 1].Hemispherical;
        }
      }
    }
  }

  // Precompute preedit sub-rectangles
  _PrecomputePreeditRects(_preeditRect, _context.preedit, _preeditBeforeRect,
                          _preeditHiliteRect, _preeditAfterRect);

  // Precompute auxiliary sub-rectangles
  _PrecomputePreeditRects(_auxiliaryRect, _context.aux, _auxBeforeRect,
                          _auxHiliteRect, _auxAfterRect);

  // truely draw content size calculation
  deflate_rect(_contentRect, offsetX, offsetY);
}
