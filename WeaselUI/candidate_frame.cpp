#include "candidate_frame.h"

#include "FullScreenLayout.h"
#include "layout_metrics.h"
#include "HorizontalLayout.h"
#include "VHorizontalLayout.h"
#include "VerticalLayout.h"

#include <algorithm>
#include <memory>
#include <utility>

import weasel.geometry;

namespace weasel {
namespace {
[[nodiscard]] bool should_hide(const Context& context,
                               const Status& status,
                               const UIStyle& style,
                               bool in_server,
                               float scale) {
  const bool show_icon =
      status.ascii_mode || !status.composing || !context.aux.empty();
  const bool show_tips =
      in_server && ((!context.aux.empty() && context.cinfo.empty() &&
                     context.preedit.empty()) ||
                    (context.empty() && show_icon));
  const bool schema_menu = status.schema_id == L".default";
  const bool negative_margin =
      static_cast<int>(static_cast<float>(style.margin_x) * scale) < 0 ||
      static_cast<int>(static_cast<float>(style.margin_y) * scale) < 0;
  return (style.inline_preedit && context.cinfo.empty() && !show_tips) ||
         (negative_margin && !show_tips && !schema_menu);
}
}  // namespace

layout_result capture_layout(Layout& layout, std::size_t count) {
  layout_result result{
      .size = layout.GetContentSize(),
      .content = layout.GetContentRect(),
      .highlight = layout.GetHighlightRect(),
      .status_icon = layout.GetStatusIconRect(),
      .previous_page = layout.GetPrepageRect(),
      .next_page = layout.GetNextpageRect(),
      .preedit = {layout.GetPreeditRect(), layout.GetPreeditBeforeRect(),
                  layout.GetPreeditHiliteRect(), layout.GetPreeditAfterRect()},
      .auxiliary = {layout.GetAuxiliaryRect(), layout.GetAuxBeforeRect(),
                    layout.GetAuxHiliteRect(), layout.GetAuxAfterRect()},
      .preedit_range = layout.GetPreeditRange(),
      .text_rounding = layout.GetTextRoundInfo(),
      .offset_x = layout.offsetX,
      .offset_y = layout.offsetY,
      .mark_width = layout.mark_width,
      .mark_height = layout.mark_height,
      .mark_gap = layout.mark_gap,
      .inline_preedit = layout.IsInlinePreedit(),
      .show_status_icon = layout.ShouldDisplayStatusIcon(),
  };
  count = (std::min)(count, static_cast<std::size_t>(max_candidate_count));
  result.candidates.reserve(count);
  for (std::size_t i = 0; i < count; ++i) {
    const auto index = static_cast<int>(i);
    result.candidates.push_back(
        {layout.GetCandidateRect(index), layout.GetCandidateLabelRect(index),
         layout.GetCandidateTextRect(index),
         layout.GetCandidateCommentRect(index), layout.GetRoundInfo(index)});
  }
  return result;
}

std::optional<candidate_frame> build_candidate_frame(Context context,
                                                     Status status,
                                                     UIStyle style,
                                                     bool in_server,
                                                     const RECT& work_area,
                                                     layout_metrics& metrics,
                                                     std::uint64_t revision) {
  std::unique_ptr<Layout> algorithm;
  switch (style.layout_type) {
    case UIStyle::LAYOUT_VERTICAL:
    case UIStyle::LAYOUT_VERTICAL_FULLSCREEN:
      algorithm =
          std::make_unique<VerticalLayout>(style, context, status, metrics);
      break;
    case UIStyle::LAYOUT_HORIZONTAL:
    case UIStyle::LAYOUT_HORIZONTAL_FULLSCREEN:
      algorithm =
          std::make_unique<HorizontalLayout>(style, context, status, metrics);
      break;
    case UIStyle::LAYOUT_VERTICAL_TEXT:
    case UIStyle::LAYOUT_VERTICAL_TEXT_FULLSCREEN:
      algorithm =
          std::make_unique<VHorizontalLayout>(style, context, status, metrics);
      break;
    default:
      return std::nullopt;
  }
  if (is_fullscreen_layout(style.layout_type)) {
    algorithm = std::make_unique<FullScreenLayout>(
        style, context, status, work_area, std::move(algorithm), metrics);
  }
  algorithm->DoLayout();
  auto geometry = capture_layout(*algorithm, context.cinfo.candies.size());
  algorithm.reset();
  const bool hidden =
      should_hide(context, status, style, in_server, metrics.dpi_scale());
  return candidate_frame{std::move(context), std::move(status),
                         std::move(style),   std::move(geometry),
                         revision,           hidden,
                         metrics.dpi_scale()};
}

frame_offsets calculate_offsets(const candidate_frame& frame,
                                float scale,
                                bool reversed) {
  frame_offsets result{};
  const auto& layout = frame.layout;
  if (!reversed || layout.candidates.empty())
    return result;
  const auto last_bottom = layout.candidates.back().bounds.bottom;
  const bool has_preedit =
      !layout.inline_preedit && !frame.context.preedit.empty();
  const bool has_aux = !frame.context.aux.empty();
  result.preedit = has_preedit ? last_bottom - layout.preedit.bounds.bottom : 0;
  result.auxiliary = has_aux ? last_bottom - layout.auxiliary.bounds.bottom : 0;
  const int spacing =
      static_cast<int>(static_cast<float>(frame.style.spacing) * scale);
  const int base_gap = has_aux ? rect_height(layout.auxiliary.bounds) + spacing
                       : has_preedit
                           ? rect_height(layout.preedit.bounds) + spacing
                           : 0;
  const int candidate_spacing = static_cast<int>(
      static_cast<float>(frame.style.candidate_spacing) * scale);
  for (std::size_t i = 0; i < layout.candidates.size(); ++i) {
    const auto bottom = layout.candidates.at(i).bounds.bottom;
    result.candidates.at(i) = i == 0 ? last_bottom - base_gap - bottom
                                     : layout.candidates.at(i - 1).bounds.top +
                                           result.candidates.at(i - 1) -
                                           candidate_spacing - bottom;
  }
  return result;
}

RECT candidate_hit_rect(const candidate_frame& frame,
                        const frame_offsets& offsets,
                        float scale,
                        int index) {
  if (index < 0 || index >= frame.count())
    return {};
  const auto i = static_cast<std::size_t>(index);
  auto rect = frame.layout.candidates.at(i).bounds;
  ::OffsetRect(&rect, 0, offsets.candidates.at(i));
  ::InflateRect(&rect,
                static_cast<int>(
                    static_cast<float>(frame.style.hilite_padding_x) * scale),
                static_cast<int>(
                    static_cast<float>(frame.style.hilite_padding_y) * scale));
  return rect;
}

bool same_candidate_page(const candidate_frame& first,
                         const candidate_frame& second) {
  const auto& a = first.context;
  const auto& b = second.context;
  return first.status.schema_id == second.status.schema_id &&
         a.preedit == b.preedit && a.aux == b.aux &&
         a.cinfo.currentPage == b.cinfo.currentPage &&
         a.cinfo.totalPages == b.cinfo.totalPages &&
         a.cinfo.is_last_page == b.cinfo.is_last_page &&
         first.status.composing == second.status.composing &&
         first.status.ascii_mode == second.status.ascii_mode &&
         first.status.disabled == second.status.disabled &&
         a.cinfo.candies == b.cinfo.candies &&
         a.cinfo.labels == b.cinfo.labels &&
         a.cinfo.comments == b.cinfo.comments;
}
bool same_hit_geometry(const candidate_frame& first,
                       const candidate_frame& second) {
  const auto& a = first.layout;
  const auto& b = second.layout;
  if (first.hidden || second.hidden || !same_candidate_page(first, second) ||
      first.dpi_scale != second.dpi_scale || first.style != second.style ||
      a.inline_preedit != b.inline_preedit || a.size.cx != b.size.cx ||
      a.size.cy != b.size.cy ||
      !EqualRect(&a.preedit.bounds, &b.preedit.bounds) ||
      !EqualRect(&a.auxiliary.bounds, &b.auxiliary.bounds) ||
      !EqualRect(&a.previous_page, &b.previous_page) ||
      !EqualRect(&a.next_page, &b.next_page) ||
      a.candidates.size() != b.candidates.size())
    return false;
  for (std::size_t i = 0; i < a.candidates.size(); ++i)
    if (!EqualRect(&a.candidates.at(i).bounds, &b.candidates.at(i).bounds))
      return false;
  return true;
}

bool accepts_event(const candidate_frame& frame,
                   const candidate_event& event) noexcept {
  if (frame.hidden || event.revision != frame.revision)
    return false;
  switch (event.action) {
    case candidate_action::none:
      return false;
    case candidate_action::select:
    case candidate_action::highlight:
      return event.index < frame.layout.candidates.size();
    case candidate_action::previous_page:
      return frame.context.cinfo.currentPage != 0;
    case candidate_action::next_page:
      return !frame.context.cinfo.is_last_page;
    case candidate_action::scroll_up:
    case candidate_action::scroll_down:
      return true;
  }
  return false;
}
}  // namespace weasel
