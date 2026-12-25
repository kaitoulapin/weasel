#include "StandardLayout.h"
#include <array>

import weasel.geometry;

using namespace weasel;

const std::wstring StandardLayout::_pre = L"<";
const std::wstring StandardLayout::_next = L">";

namespace {
std::wstring FormatCandidateLabel(const std::wstring& label,
                                  const std::wstring& format) {
  static_assert(sizeof(wchar_t) == sizeof(std::uint16_t));
  // NOLINTBEGIN(cppcoreguidelines-pro-type-reinterpret-cast)
  auto result = layout_data::format_candidate_label(
      {reinterpret_cast<const std::uint16_t*>(label.data()), label.size()},
      {reinterpret_cast<const std::uint16_t*>(format.data()), format.size()});
  // NOLINTEND(cppcoreguidelines-pro-type-reinterpret-cast)
  return {result.begin(), result.end()};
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
      const auto measured = layout_data::text_extent(
          {{beforesz.cx, beforesz.cy},
           {hilitedsz.cx, hilitedsz.cy},
           {aftersz.cx, aftersz.cy}},
          _style.layout_type == UIStyle::LAYOUT_VERTICAL_TEXT ||
              _style.layout_type == UIStyle::LAYOUT_VERTICAL_TEXT_FULLSCREEN,
          _style.hilite_spacing);
      size = {measured.width, measured.height};
    } else
      size = _metrics.measure(preedit, text_role::preedit);
  }
  return size;
}

namespace {
layout_data::Extent to_extent(SIZE value) {
  return {value.cx, value.cy};
}

layout_data::Rect to_layout_rect(RECT value) {
  return {value.left, value.top, value.right, value.bottom};
}

RECT from_layout_rect(layout_data::Rect value) {
  return {value.left, value.top, value.right, value.bottom};
}

layout_data::LineMetrics to_line_metrics(text_line_metrics value) {
  return {value.height, value.baseline};
}

layout_data::Alignment to_alignment(UIStyle::LayoutAlignType value) {
  switch (value) {
    case UIStyle::ALIGN_CENTER:
      return layout_data::Alignment::Center;
    case UIStyle::ALIGN_BOTTOM:
      return layout_data::Alignment::Bottom;
    default:
      return layout_data::Alignment::Top;
  }
}
}  // namespace

layout_data::PlacementOptions StandardLayout::placement_options(
    int width,
    int height,
    int base_offset,
    int minimum_text_width,
    int minimum_comment_width) const {
  return {
      .initial_extent = {width, height},
      .offset_x = offsetX,
      .offset_y = offsetY,
      .margin_x = real_margin_x,
      .margin_y = real_margin_y,
      .spacing = _style.spacing,
      .candidate_spacing = _style.candidate_spacing,
      .hilite_spacing = _style.hilite_spacing,
      .max_width = _style.max_width,
      .max_height = _style.max_height,
      .mark_gap = base_offset,
      .highlighted = static_cast<std::size_t>(id),
      .reserve_mark_space = _style.reserve_mark_space,
      .automatic_line_box = uses_automatic_line_box(_style),
      .alignment = to_alignment(_style.align_type),
      .label_line = to_line_metrics(_candidateLabelLineMetrics),
      .candidate_line = to_line_metrics(_candidateTextLineMetrics),
      .comment_line = to_line_metrics(_candidateCommentLineMetrics),
      .label_enabled = labelFontValid != 0,
      .text_enabled = textFontValid != 0,
      .minimum_text_width = minimum_text_width,
      .minimum_comment_width = minimum_comment_width,
      .right_to_left = _style.vertical_right_to_left,
      .vertical_text_left_to_right = _style.vertical_text_left_to_right,
      .vertical_text_wrap = _style.vertical_text_with_wrap,
      .rtl_origin_present =
          (!IsInlinePreedit() && !_context.preedit.str.empty()) ||
          !_context.aux.str.empty(),
      .rtl_origin = !IsInlinePreedit() && !_context.preedit.str.empty()
                        ? _preeditRect.left
                        : _auxiliaryRect.left,
  };
}

layout_data::Placement StandardLayout::place_candidates(
    const layout_data::PlacementOptions& options,
    placement_kind kind) const {
  std::array<layout_data::MeasuredCandidate, max_candidate_count> measured{};
  const auto count = static_cast<std::size_t>(candidates_count);
  for (std::size_t i = 0; i < count; ++i) {
    const auto color = i == options.highlighted
                           ? _style.hilited_comment_text_color
                           : _style.comment_text_color;
    measured.at(i) = {
        .label = to_extent(_candidateLabelSizes.at(i)),
        .text = to_extent(_candidateTextSizes.at(i)),
        .comment = to_extent(_candidateCommentSizes.at(i)),
        .comment_visible =
            !comments.at(i).str.empty() && cmtFontValid && (color & 0xff000000),
        .previous_comment = to_layout_rect(_candidateCommentRects[i]),
    };
  }
  const rust::Slice<const layout_data::MeasuredCandidate> input{measured.data(),
                                                                count};
  switch (kind) {
    case placement_kind::vertical:
      return layout_data::place_vertical(options, input);
    case placement_kind::vertical_text:
      return layout_data::place_vertical_text(options, input);
    default:
      return layout_data::place_horizontal(options, input);
  }
}

void StandardLayout::apply_placement(const layout_data::Placement& placement) {
  std::size_t i = 0;
  for (const auto& candidate : placement.candidates) {
    _candidateRects[i] = from_layout_rect(candidate.bounds);
    _candidateLabelRects[i] = from_layout_rect(candidate.label);
    _candidateTextRects[i] = from_layout_rect(candidate.text);
    _candidateCommentRects[i] = from_layout_rect(candidate.comment);
    ++i;
  }
}

void StandardLayout::relocate_vertical_text_header(
    const layout_data::Placement& placement) {
  if (_style.vertical_text_left_to_right || placement.candidates.empty())
    return;
  const auto right = placement.candidates.front().bounds.right;
  if (!IsInlinePreedit() && !_context.preedit.str.empty())
    ::OffsetRect(&_preeditRect, right + _style.spacing - _preeditRect.left, 0);
  if (!_context.aux.str.empty())
    ::OffsetRect(&_auxiliaryRect, right + _style.spacing - _auxiliaryRect.left,
                 0);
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
  const bool auto_line_box = uses_automatic_line_box(_style);
  _candidateLabelLineMetrics = auto_line_box && labelFontValid
                                   ? _metrics.line_metrics(text_role::label)
                                   : text_line_metrics{0, 0};
  _candidateTextLineMetrics = auto_line_box && textFontValid
                                  ? _metrics.line_metrics(text_role::candidate)
                                  : text_line_metrics{0, 0};
  _candidateCommentLineMetrics = auto_line_box && cmtFontValid
                                     ? _metrics.line_metrics(text_role::comment)
                                     : text_line_metrics{0, 0};
  for (size_t i = 0; i < candidates.size(); ++i) {
    SIZE labelSize(0, 0), textSize(0, 0), commentSize(0, 0);
    if (labelFontValid) {
      const auto label =
          FormatCandidateLabel(labels.at(i).str, _style.label_text_format);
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
    _markTextSize = _metrics.measure(_style.mark_text, text_role::mark);
  } else {
    _markTextSize = SIZE(0, 0);
  }
}

layout_data::ChromeOptions StandardLayout::chrome_options(bool vertical) const {
  return {
      .vertical_text = vertical,
      .wrapped = vertical && _style.vertical_text_with_wrap,
      .fullscreen = is_fullscreen_layout(_style.layout_type),
      .show_icon = ShouldDisplayStatusIcon(),
      .icon_size = status_icon_size,
      .offset_x = offsetX,
      .offset_y = offsetY,
      .margin_x = real_margin_x,
      .margin_y = real_margin_y,
      .spacing = _style.spacing,
      .hilite_spacing = _style.hilite_spacing,
      .hilite_padding_x = _style.hilite_padding_x,
      .hilite_padding_y = _style.hilite_padding_y,
      .border = _style.border,
  };
}

void StandardLayout::_UpdateStatusIconLayout(int& width, int& height) {
  const bool vertical =
      _style.layout_type == UIStyle::LAYOUT_VERTICAL_TEXT ||
      _style.layout_type == UIStyle::LAYOUT_VERTICAL_TEXT_FULLSCREEN;
  const auto result = layout_data::status_icon(
      chrome_options(vertical), {width, height}, to_layout_rect(_preeditRect),
      to_layout_rect(_auxiliaryRect), to_layout_rect(_statusIconRect));
  width = result.extent.width;
  height = result.extent.height;
  _statusIconRect = from_layout_rect(result.rect);
}

void StandardLayout::_CalcPageIndicator(bool vertical_text_layout,
                                        int& pgw,
                                        int& pgh) {
  SIZE previous{}, next{};
  if (vertical_text_layout && _style.vertical_text_with_wrap) {
    previous = _pagePrevSize;
    next = _pageNextSize;
  } else if (!IsInlinePreedit()) {
    previous = _metrics.measure(_pre, text_role::preedit);
    next = _metrics.measure(_next, text_role::preedit);
  }
  if (!_pageEnabled) {
    pgw = pgh = 0;
    return;
  }
  const auto area =
      layout_data::page_extent(chrome_options(vertical_text_layout),
                               to_extent(previous), to_extent(next));
  pgw = area.width;
  pgh = area.height;
}

void StandardLayout::layout_page_buttons(bool vertical, int pgw, int pgh) {
  if (!_pageEnabled || !candidates_count || _style.inline_preedit)
    return;
  const auto buttons = layout_data::page_buttons(
      chrome_options(vertical), to_extent(_contentSize),
      to_layout_rect(_preeditRect), {pgw, pgh}, to_extent(_pagePrevSize),
      to_extent(_pageNextSize));
  _prePageRect = from_layout_rect(buttons.previous);
  _nextPageRect = from_layout_rect(buttons.next);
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

namespace {
layout_data::Corners layout_corners(corner_rounding value) {
  return {value.top_left, value.bottom_left, value.top_right,
          value.bottom_right, value.hemispherical};
}

corner_rounding native_corners(layout_data::Corners value) {
  return {value.top_left, value.bottom_left, value.top_right,
          value.bottom_right, value.hemispherical};
}
}  // namespace

void StandardLayout::_PrepareRoundInfo(
    const layout_data::Placement& placement) {
  const auto overflows = [&](RECT rect) {
    ::InflateRect(&rect, _style.hilite_padding_x, _style.hilite_padding_y);
    return _IsHighlightOverCandidateWindow(rect);
  };
  const bool text_overflow = !_style.inline_preedit && overflows(_preeditRect);
  const bool first_overflow = candidates_count && overflows(_candidateRects[0]);
  const bool vertical_text =
      _style.layout_type == UIStyle::LAYOUT_VERTICAL_TEXT ||
      _style.layout_type == UIStyle::LAYOUT_VERTICAL_TEXT_FULLSCREEN;
  const bool horizontal =
      _style.layout_type == UIStyle::LAYOUT_HORIZONTAL ||
      _style.layout_type == UIStyle::LAYOUT_HORIZONTAL_FULLSCREEN;
  const layout_data::RoundingOptions options{
      .layout = vertical_text ? layout_data::WritingLayout::VerticalText
                : horizontal  ? layout_data::WritingLayout::HorizontalList
                              : layout_data::WritingLayout::VerticalList,
      .inline_preedit = _style.inline_preedit,
      .reverse_vertical_text =
          _style.vertical_text_left_to_right &&
          _style.layout_type == UIStyle::LAYOUT_VERTICAL_TEXT,
      .vertical_text_left_to_right = _style.vertical_text_left_to_right,
      .vertical_text_wrap = vertical_text && _style.vertical_text_with_wrap,
      .text_overflow = text_overflow,
      .first_overflow = first_overflow,
  };
  std::array<layout_data::RoundingInput, max_candidate_count> candidates{};
  const auto count = static_cast<std::size_t>(candidates_count);
  for (std::size_t i = 0; i < count; ++i) {
    candidates.at(i) = {
        .row = placement.candidates.at(i).row,
        .overflow =
            (text_overflow || first_overflow) && overflows(_candidateRects[i]),
        .corners = layout_corners(_roundInfo[i]),
    };
  }
  const rust::Slice<layout_data::RoundingInput> inputs{candidates.data(),
                                                       count};
  _textRoundInfo = native_corners(layout_data::corner_policy(
      options, layout_corners(_textRoundInfo), inputs));
  for (std::size_t i = 0; i < count; ++i)
    _roundInfo[i] = native_corners(candidates.at(i).corners);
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

  layout_data::TextSegments segments{};
  if (range.start > 0)
    segments.before = to_extent(
        _metrics.measure(text.str.substr(0, range.start), text_role::preedit));
  segments.highlighted = to_extent(
      _metrics.measure(text.str.substr(range.start, range.end - range.start),
                       text_role::preedit));
  if (range.end < static_cast<int>(text.str.length()))
    segments.after = to_extent(
        _metrics.measure(text.str.substr(range.end), text_role::preedit));
  const bool vertical =
      _style.layout_type == UIStyle::LAYOUT_VERTICAL_TEXT ||
      _style.layout_type == UIStyle::LAYOUT_VERTICAL_TEXT_FULLSCREEN;
  const auto rects = layout_data::text_segment_rects(
      to_layout_rect(baseRect), segments, vertical, _style.hilite_spacing);
  beforeRect = from_layout_rect(rects.before);
  hiliteRect = from_layout_rect(rects.highlighted);
  afterRect = from_layout_rect(rects.after);
}

int StandardLayout::_CalcMarkMetrics(bool vertical_text_layout) {
  const bool enabled = (_style.hilited_mark_color & 0xff000000) != 0;
  const bool wrapped = vertical_text_layout && _style.vertical_text_with_wrap;
  if (!enabled || !candidates_count) {
    // The old wrapped layout retains its initial mark fields for empty pages.
    if (wrapped)
      return enabled ? mark_gap : 0;
    mark_width = mark_height = mark_gap = 0;
    return 0;
  }
  const auto size =
      _style.mark_text.empty() ? _metrics.measure(L"|", text_role::mark)
      : wrapped ? _metrics.measure(_style.mark_text, text_role::mark)
                : _markTextSize;
  const auto mark = layout_data::mark_geometry(
      to_extent(size), !_style.mark_text.empty(), vertical_text_layout,
      _style.linespacing && _style.baseline, _style.linespacing,
      _style.hilite_spacing);
  mark_width = mark.width;
  mark_height = mark.height;
  mark_gap = mark.gap;
  return mark_gap;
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
  const auto result = layout_data::inline_block(
      chrome_options(vertical_text_layout), {width, height}, to_extent(size),
      {pgw, pgh}, base_coord, is_preedit);
  width = result.extent.width;
  height = result.extent.height;
  rect = from_layout_rect(result.rect);
}
