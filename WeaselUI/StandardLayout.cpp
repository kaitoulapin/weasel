#include "StandardLayout.h"

import weasel.geometry;

using namespace weasel;

const std::wstring StandardLayout::_pre = L"<";
const std::wstring StandardLayout::_next = L">";

namespace {
std::wstring FormatCandidateLabel(const std::wstring& label,
                                  const wchar_t* format) {
  wchar_t buffer[128];
  swprintf_s<128>(buffer, format, label.c_str());
  return std::wstring(buffer);
}
}  // namespace

SIZE StandardLayout::_GetPreeditSize(const Text& text) {
  const std::wstring& preedit = text.str;
  const std::vector<TextAttribute>& attrs = text.attributes;
  SIZE size(0, 0);
  if (!preedit.empty()) {
    weasel::TextRange range;
    for (size_t j = 0; j < attrs.size(); ++j)
      if (attrs[j].type == weasel::HIGHLIGHTED)
        range = attrs[j].range;
    if (range.start < range.end) {
      std::wstring before_str = preedit.substr(0, range.start);
      std::wstring hilited_str =
          preedit.substr(range.start, range.end - range.start);
      std::wstring after_str = preedit.substr(range.end);
      SIZE beforesz{}, hilitedsz{}, aftersz{};
      beforesz = _metrics.measure(before_str, text_role::preedit);
      hilitedsz = _metrics.measure(hilited_str, text_role::preedit);
      aftersz = _metrics.measure(after_str, text_role::preedit);
      auto width_max = 0, height_max = 0;
      if (_style.layout_type == UIStyle::LAYOUT_VERTICAL_TEXT ||
          _style.layout_type == UIStyle::LAYOUT_VERTICAL_TEXT_FULLSCREEN) {
        width_max = max_value(width_max, beforesz.cx, hilitedsz.cx, aftersz.cx);
        height_max += beforesz.cy + (beforesz.cy > 0) * _style.hilite_spacing;
        height_max += hilitedsz.cy + (hilitedsz.cy > 0) * _style.hilite_spacing;
        height_max += aftersz.cy;
      } else {
        height_max =
            max_value(height_max, beforesz.cy, hilitedsz.cy, aftersz.cy);
        width_max += beforesz.cx + (beforesz.cx > 0) * _style.hilite_spacing;
        width_max += hilitedsz.cx + (hilitedsz.cx > 0) * _style.hilite_spacing;
        width_max += aftersz.cx;
      }
      size.cx = width_max;
      size.cy = height_max;
    } else
      size = _metrics.measure(preedit, text_role::preedit);
  }
  return size;
}

void StandardLayout::RecalculateSizes() {
  _preeditSize = _GetPreeditSize(_context.preedit);
  _range = TextRange();
  for (size_t j = 0; j < _context.preedit.attributes.size(); ++j)
    if (_context.preedit.attributes[j].type == HIGHLIGHTED)
      _range = _context.preedit.attributes[j].range;
  _auxSize = _GetPreeditSize(_context.aux);
  _pagePrevSize = _metrics.measure(_pre, text_role::preedit);
  _pageNextSize = _metrics.measure(_next, text_role::preedit);

  // Precompute candidate sizes
  _candidateLabelSizes.clear();
  _candidateTextSizes.clear();
  _candidateCommentSizes.clear();
  const bool stable_horizontal =
      _style.layout_type == UIStyle::LAYOUT_HORIZONTAL ||
      _style.layout_type == UIStyle::LAYOUT_HORIZONTAL_FULLSCREEN;
  _candidateLabelLineMetrics = stable_horizontal && labelFontValid
                                   ? _metrics.line_metrics(text_role::label)
                                   : text_line_metrics{0, 0};
  _candidateTextLineMetrics = stable_horizontal && textFontValid
                                  ? _metrics.line_metrics(text_role::candidate)
                                  : text_line_metrics{0, 0};
  _candidateCommentLineMetrics = stable_horizontal && cmtFontValid
                                     ? _metrics.line_metrics(text_role::comment)
                                     : text_line_metrics{0, 0};
  for (size_t i = 0; i < candidates.size(); ++i) {
    SIZE labelSize(0, 0), textSize(0, 0), commentSize(0, 0);
    if (labelFontValid) {
      const auto label = FormatCandidateLabel(labels.at(i).str,
                                              _style.label_text_format.c_str());
      labelSize = _metrics.measure(label, text_role::label);
    }
    if (textFontValid) {
      textSize = _metrics.measure(candidates.at(i).str, text_role::candidate);
    }
    if (cmtFontValid) {
      commentSize = _metrics.measure(comments.at(i).str, text_role::comment);
    }
    _candidateLabelSizes.push_back(labelSize);
    _candidateTextSizes.push_back(textSize);
    _candidateCommentSizes.push_back(commentSize);
  }

  // Recalculate mark size
  if (!_style.mark_text.empty()) {
    _markTextSize = _metrics.measure(_style.mark_text, text_role::candidate);
  } else {
    _markTextSize = SIZE(0, 0);
  }
}

void StandardLayout::_UpdateStatusIconLayout(int* width, int* height) {
  // rule 1. status icon is middle-aligned with preedit text or auxiliary text,
  // whichever comes first rule 2. there is a spacing between preedit/aux text
  // and the status icon rule 3. status icon is right aligned in WeaselPanel,
  // when [margin_x + width(preedit/aux) + spacing + width(icon) + margin_x] <
  // style.min_width
  if (ShouldDisplayStatusIcon()) {
    if (_style.layout_type == UIStyle::LAYOUT_VERTICAL_TEXT ||
        _style.layout_type == UIStyle::LAYOUT_VERTICAL_TEXT_FULLSCREEN) {
      int top = 0, middle = 0;
      if (!rect_is_null(_preeditRect)) {
        top = _preeditRect.bottom + _style.spacing;
        middle = (_preeditRect.left + _preeditRect.right) / 2;
      } else if (!rect_is_null(_auxiliaryRect)) {
        top = _auxiliaryRect.bottom + _style.spacing;
        middle = (_auxiliaryRect.left + _auxiliaryRect.right) / 2;
      }
      if (top && middle) {
        int bottom_alignment = *height - real_margin_y - status_icon_size;
        if (top > bottom_alignment) {
          *height = top + status_icon_size + real_margin_y;
        } else {
          top = bottom_alignment;
        }
        ::SetRect(&_statusIconRect, middle - status_icon_size / 2 + 1, top,
                  middle + status_icon_size / 2 + 1,
                  top + status_icon_size + 1);
      } else {
        ::SetRect(&_statusIconRect, 0, 0, status_icon_size, status_icon_size);
        ::OffsetRect(&_statusIconRect, offsetX, offsetY);
        *width = status_icon_size;
        *height =
            (_style.vertical_text_with_wrap ? offsetY : 0) + status_icon_size;
      }
    } else {
      int left = 0, middle = 0;
      if (!rect_is_null(_preeditRect)) {
        left = _preeditRect.right + _style.spacing;
        middle = (_preeditRect.top + _preeditRect.bottom) / 2;
      } else if (!rect_is_null(_auxiliaryRect)) {
        left = _auxiliaryRect.right + _style.spacing;
        middle = (_auxiliaryRect.top + _auxiliaryRect.bottom) / 2;
      }
      if (left && middle) {
        int right_alignment = *width - real_margin_x - status_icon_size;
        if (left > right_alignment) {
          *width = left + status_icon_size + real_margin_x;
        } else {
          left = right_alignment;
        }
        ::SetRect(&_statusIconRect, left, middle - status_icon_size / 2 + 1,
                  left + status_icon_size, middle + status_icon_size / 2 + 1);
      } else {
        ::SetRect(&_statusIconRect, 0, 0, status_icon_size, status_icon_size);
        ::OffsetRect(&_statusIconRect, offsetX, offsetY);
        *width = *height = status_icon_size;
      }
    }
  }
  if (is_fullscreen_layout(_style.layout_type))
    ::OffsetRect(&_statusIconRect, -_style.border, -_style.border);
}

void StandardLayout::_CalcPageIndicator(bool vertical_text_layout,
                                        int& pgw,
                                        int& pgh) {
  SIZE pgszl{}, pgszr{};
  if (!IsInlinePreedit()) {
    pgszl = _metrics.measure(_pre, text_role::preedit);
    pgszr = _metrics.measure(_next, text_role::preedit);
  }
  if (!_pageEnabled) {
    pgw = 0;
    pgh = 0;
    return;
  }
  if (vertical_text_layout) {
    pgh = pgszl.cy + pgszr.cy + _style.hilite_spacing +
          _style.hilite_padding_y * 2;
    pgw = max_value(pgszl.cx, pgszr.cx);
  } else {
    pgw = pgszl.cx + pgszr.cx + _style.hilite_spacing +
          _style.hilite_padding_x * 2;
    pgh = max_value(pgszl.cy, pgszr.cy);
  }
}

bool StandardLayout::IsInlinePreedit() const {
  return _style.inline_preedit &&
         (_style.client_caps & weasel::INLINE_PREEDIT_CAPABLE) != 0 &&
         _style.layout_type != UIStyle::LAYOUT_VERTICAL_FULLSCREEN &&
         _style.layout_type != UIStyle::LAYOUT_HORIZONTAL_FULLSCREEN;
}

bool StandardLayout::ShouldDisplayStatusIcon() const {
  // rule 1. emphasis ascii mode
  // rule 2. show status icon when switching mode
  // rule 3. always show status icon with tips
  // rule 4. rule 3 excluding tips FullScreenLayout with strings
  return ((_status.ascii_mode && !_style.inline_preedit) ||
          !_status.composing || !_context.aux.empty()) &&
         !((_style.layout_type == UIStyle::LAYOUT_HORIZONTAL_FULLSCREEN ||
            _style.layout_type == UIStyle::LAYOUT_VERTICAL_FULLSCREEN ||
            _style.layout_type == UIStyle::LAYOUT_VERTICAL_TEXT_FULLSCREEN) &&
           !_context.aux.empty());
}

bool StandardLayout::_IsHighlightOverCandidateWindow(const RECT& rc) {
  return _metrics.highlight_overflow(_bgRect, rc, _style.round_corner_ex,
                                     _style.round_corner);
}

void StandardLayout::_PrepareRoundInfo() {
  const int tmp[6] = {
      UIStyle::LAYOUT_VERTICAL,      UIStyle::LAYOUT_HORIZONTAL,
      UIStyle::LAYOUT_VERTICAL_TEXT, UIStyle::LAYOUT_VERTICAL,
      UIStyle::LAYOUT_HORIZONTAL,    UIStyle::LAYOUT_VERTICAL_TEXT};
  int style_layout = _style.layout_type;
  if (style_layout < UIStyle::LAYOUT_VERTICAL ||
      style_layout >= UIStyle::LAYOUT_TYPE_LAST) {
    style_layout = UIStyle::LAYOUT_VERTICAL;
  }
  int layout_type = tmp[style_layout];
  bool textHemispherical = false, cand0Hemispherical = false;
  if (!_style.inline_preedit) {
    RECT textRect(_preeditRect);
    ::InflateRect(&textRect, _style.hilite_padding_x, _style.hilite_padding_y);
    textHemispherical = _IsHighlightOverCandidateWindow(textRect);
    const bool hilite_rd_info[3][2][4] = {
        // vertical
        {{textHemispherical, textHemispherical && (!candidates_count), false,
          false},
         {true, true, true, true}},
        // horizontal
        {{textHemispherical, textHemispherical && (!candidates_count), false,
          false},
         {true, true, true, true}},
        // vertical text
        {{textHemispherical && (!candidates_count), false, textHemispherical,
          false},
         {true, true, true, true}}};

    _textRoundInfo.top_left =
        hilite_rd_info[layout_type][!textHemispherical][0];
    _textRoundInfo.bottom_left =
        hilite_rd_info[layout_type][!textHemispherical][1];
    _textRoundInfo.top_right =
        hilite_rd_info[layout_type][!textHemispherical][2];
    _textRoundInfo.bottom_right =
        hilite_rd_info[layout_type][!textHemispherical][3];
    _textRoundInfo.hemispherical = textHemispherical;
    if (_style.vertical_text_left_to_right &&
        _style.layout_type == UIStyle::LAYOUT_VERTICAL_TEXT) {
      std::swap(_textRoundInfo.top_left, _textRoundInfo.top_right);
    }
  }

  if (candidates_count) {
    RECT cand0Rect(_candidateRects[0]);
    ::InflateRect(&cand0Rect, _style.hilite_padding_x, _style.hilite_padding_y);
    cand0Hemispherical = _IsHighlightOverCandidateWindow(cand0Rect);
    if (textHemispherical || cand0Hemispherical) {
      // if (current_hemispherical_dome_status) _textRoundInfo.hemispherical =
      // true;
      //  level 0: m_style.layout_type == UIStyle::LAYOUT_HORIZONTAL
      //  level 1: m_style.inline_preedit
      //  level 2: BackType
      //  level 3: top_left, bottom_left,
      //  top_right, bottom_right
      const static bool is_to_round_corner[3][2][5][4] = {
          // LAYOUT_VERTICAL
          {// not inline_preedit
           {
               {false, false, false, false},  // FIRST_CAND
               {false, false, false, false},  // MID_CAND
               {false, true, false, true},    // LAST_CAND
               {false, true, false, true},    // ONLY_CAND
           },
           // inline_preedit
           {
               {true, false, true, false},    // FIRST_CAND
               {false, false, false, false},  // MID_CAND
               {false, true, false, true},    // LAST_CAND
               {true, true, true, true},      // ONLY_CAND
           }},
          // LAYOUT_HORIZONTAL
          {// not inline_preedit
           {
               {false, true, false, false},   // FIRST_CAND
               {false, false, false, false},  // MID_CAND
               {false, false, false, true},   // LAST_CAND
               {false, true, false, true},    // ONLY_CAND
           },
           // inline_preedit
           {
               {true, true, false, false},    // FIRST_CAND
               {false, false, false, false},  // MID_CAND
               {false, false, true, true},    // LAST_CAND
               {true, true, true, true},      // ONLY_CAND
           }},
          // LAYOUT_VERTICAL_TEXT
          {// not inline_preedit
           {
               {false, false, false, false},  // FIRST_CAND
               {false, false, false, false},  // MID_CAND
               {true, true, false, false},    // LAST_CAND
               {false, false, true, true},    // ONLY_CAND
           },
           // inline_preedit
           {
               {false, false, true, true},    // FIRST_CAND
               {false, false, false, false},  // MID_CAND
               {true, true, false, false},    // LAST_CAND
               {true, true, true, true},      // ONLY_CAND
           }},
      };
      for (auto i = 0; i < candidates_count; i++) {
        RECT hilite_rect(_candidateRects[i]);
        ::InflateRect(&hilite_rect, _style.hilite_padding_x,
                      _style.hilite_padding_y);
        bool current_hemispherical_dome_status =
            _IsHighlightOverCandidateWindow(hilite_rect);
        int type = 0;               // default FIRST_CAND
        if (candidates_count == 1)  // ONLY_CAND
          type = 3;
        else if (i != 0 && i != candidates_count - 1)  // MID_CAND
          type = 1;
        else if (i == candidates_count - 1)  // LAST_CAND
          type = 2;
        _roundInfo[i].top_left =
            is_to_round_corner[layout_type][_style.inline_preedit][type][0];
        _roundInfo[i].bottom_left =
            is_to_round_corner[layout_type][_style.inline_preedit][type][1];
        _roundInfo[i].top_right =
            is_to_round_corner[layout_type][_style.inline_preedit][type][2];
        _roundInfo[i].bottom_right =
            is_to_round_corner[layout_type][_style.inline_preedit][type][3];
        _roundInfo[i].hemispherical = current_hemispherical_dome_status;
      }
      // fix round info for vetical text layout when vertical_text_left_to_right
      // is set
      if (_style.layout_type == UIStyle::LAYOUT_VERTICAL_TEXT &&
          _style.vertical_text_left_to_right) {
        if (_style.inline_preedit) {
          if (candidates_count > 1) {
            _roundInfo[candidates_count - 1].top_left =
                !_roundInfo[candidates_count - 1].top_left;
            _roundInfo[candidates_count - 1].top_right =
                !_roundInfo[candidates_count - 1].top_right;
            _roundInfo[candidates_count - 1].bottom_left =
                !_roundInfo[candidates_count - 1].bottom_left;
            _roundInfo[candidates_count - 1].bottom_right =
                !_roundInfo[candidates_count - 1].bottom_right;
            _roundInfo[0].top_left = !_roundInfo[0].top_left;
            _roundInfo[0].top_right = !_roundInfo[0].top_right;
            _roundInfo[0].bottom_left = !_roundInfo[0].bottom_left;
            _roundInfo[0].bottom_right = !_roundInfo[0].bottom_right;
          }
        } else {
          if (candidates_count > 1) {
            _roundInfo[candidates_count - 1].top_left =
                !_roundInfo[candidates_count - 1].top_left;
            _roundInfo[candidates_count - 1].top_right =
                !_roundInfo[candidates_count - 1].top_right;
            _roundInfo[candidates_count - 1].bottom_left =
                !_roundInfo[candidates_count - 1].bottom_left;
            _roundInfo[candidates_count - 1].bottom_right =
                !_roundInfo[candidates_count - 1].bottom_right;
          }
        }
      }
    }
  }
}

void StandardLayout::_PrecomputePreeditRects(const RECT& baseRect,
                                             const Text& text,
                                             RECT& beforeRect,
                                             RECT& hiliteRect,
                                             RECT& afterRect) {
  beforeRect = hiliteRect = afterRect = RECT(0, 0, 0, 0);

  if (baseRect.left >= baseRect.right || baseRect.top >= baseRect.bottom ||
      text.str.empty())
    return;

  TextRange range;
  for (size_t j = 0; j < text.attributes.size(); ++j)
    if (text.attributes[j].type == HIGHLIGHTED)
      range = text.attributes[j].range;
  if (range.start >= range.end)
    return;

  SIZE beforesz{}, hilitedsz{}, aftersz{};

  int x = baseRect.left, y = baseRect.top;

  // Before part
  if (range.start > 0) {
    beforesz =
        _metrics.measure(text.str.substr(0, range.start), text_role::preedit);
    if (beforesz.cx > 0 && beforesz.cy > 0) {
      if (_style.layout_type == UIStyle::LAYOUT_VERTICAL_TEXT ||
          _style.layout_type == UIStyle::LAYOUT_VERTICAL_TEXT_FULLSCREEN)
        beforeRect = RECT(baseRect.left, y, baseRect.right, y + beforesz.cy);
      else
        beforeRect = RECT(x, baseRect.top, x + beforesz.cx, baseRect.bottom);

      if (_style.layout_type == UIStyle::LAYOUT_VERTICAL_TEXT ||
          _style.layout_type == UIStyle::LAYOUT_VERTICAL_TEXT_FULLSCREEN)
        y += beforesz.cy + _style.hilite_spacing;
      else
        x += beforesz.cx + _style.hilite_spacing;
    }
  }

  // Highlighted part
  {
    hilitedsz =
        _metrics.measure(text.str.substr(range.start, range.end - range.start),
                         text_role::preedit);
    if (hilitedsz.cx > 0 && hilitedsz.cy > 0) {
      if (_style.layout_type == UIStyle::LAYOUT_VERTICAL_TEXT ||
          _style.layout_type == UIStyle::LAYOUT_VERTICAL_TEXT_FULLSCREEN)
        hiliteRect = RECT(baseRect.left, y, baseRect.right, y + hilitedsz.cy);
      else
        hiliteRect = RECT(x, baseRect.top, x + hilitedsz.cx, baseRect.bottom);

      if (_style.layout_type == UIStyle::LAYOUT_VERTICAL_TEXT ||
          _style.layout_type == UIStyle::LAYOUT_VERTICAL_TEXT_FULLSCREEN)
        y += hilitedsz.cy + _style.hilite_spacing;
      else
        x += hilitedsz.cx + _style.hilite_spacing;
    }
  }

  // After part
  if (range.end < static_cast<int>(text.str.length())) {
    aftersz = _metrics.measure(text.str.substr(range.end), text_role::preedit);
    if (aftersz.cx > 0 && aftersz.cy > 0) {
      if (_style.layout_type == UIStyle::LAYOUT_VERTICAL_TEXT ||
          _style.layout_type == UIStyle::LAYOUT_VERTICAL_TEXT_FULLSCREEN)
        afterRect = RECT(baseRect.left, y, baseRect.right, y + aftersz.cy);
      else
        afterRect = RECT(x, baseRect.top, x + aftersz.cx, baseRect.bottom);
    }
  }
}

int StandardLayout::_CalcMarkMetrics(bool vertical_text_layout) {
  if (!(_style.hilited_mark_color & 0xff000000) || !candidates_count) {
    mark_width = 0;
    mark_height = 0;
    mark_gap = 0;
    return 0;
  }
  SIZE sg{};
  if (_style.mark_text.empty())
    sg = _metrics.measure(L"|", text_role::candidate);
  else
    sg = _markTextSize;
  mark_width = sg.cx;
  mark_height = sg.cy;
  if (_style.mark_text.empty()) {
    if (vertical_text_layout) {
      mark_height = mark_width / 7;
      if (_style.linespacing && _style.baseline)
        mark_height =
            (int)((float)mark_height / ((float)_style.linespacing / 100.0f));
      mark_height = max_value(mark_height, 6);
    } else {
      mark_width = mark_height / 7;
      if (_style.linespacing && _style.baseline)
        mark_width =
            (int)((float)mark_width / ((float)_style.linespacing / 100.0f));
      mark_width = max_value(mark_width, 6);
    }
  }
  mark_gap = (_style.mark_text.empty())
                 ? (vertical_text_layout ? mark_height : mark_width)
                 : (vertical_text_layout ? mark_height : mark_width) +
                       _style.hilite_spacing;
  return mark_gap;
}

// CalcPageIndicator moved to StandardStandardLayout

int StandardLayout::_CalcStatusIconOffset(int extent) const {
  if (!ShouldDisplayStatusIcon())
    return 0;
  return (status_icon_size >= extent) ? (status_icon_size - extent) / 2 : 0;
}

void StandardLayout::_LayoutInlineRect(const SIZE& size,
                                       bool vertical_text_layout,
                                       bool is_preedit,
                                       int pgw,
                                       int pgh,
                                       int base_coord,
                                       int& width,
                                       int& height,
                                       RECT& rect) {
  if (vertical_text_layout) {
    int szx = is_preedit ? max_value(size.cx, pgw) : size.cx;
    int szy = is_preedit ? pgh : size.cy;
    int xoffset = _CalcStatusIconOffset(szx);
    ::SetRect(&rect, width + xoffset, base_coord, width + xoffset + size.cx,
              base_coord + size.cy);
    width += size.cx + xoffset * 2 + _style.spacing;
    height = max_value(height, offsetY + real_margin_y + size.cy + szy);
    if (ShouldDisplayStatusIcon() && is_preedit)
      height += status_icon_size;
  } else {
    int szx = is_preedit ? pgw : size.cx;
    int szy = is_preedit ? max_value(size.cy, pgh) : size.cy;
    int yoffset = _CalcStatusIconOffset(szy);
    ::SetRect(&rect, base_coord, height + yoffset, base_coord + size.cx,
              height + yoffset + size.cy);
    height += size.cy + 2 * yoffset + _style.spacing;
    width =
        max_value(width, real_margin_x * 2 + size.cx + (is_preedit ? szx : 0));
    if (ShouldDisplayStatusIcon() && is_preedit)
      width += status_icon_size;
  }
}
