#include "candidate_frame.h"

#include "layout_metrics.h"

#include <algorithm>
#include <memory>
#include <utility>

import weasel.style.snapshot;

namespace weasel {

namespace {
layout_data::Rect frame_rect(RECT value) {
  return {value.left, value.top, value.right, value.bottom};
}

layout_data::Corners frame_corners(corner_rounding value) {
  return {value.top_left, value.bottom_left, value.top_right,
          value.bottom_right, value.hemispherical};
}

layout_data::FrameRange frame_range(const TextRange& range) {
  return {range.start, range.end, range.cursor};
}

layout_data::FrameText frame_text(const Text& text) {
  layout_data::FrameText owned{.text = style_data::utf16_text(text.str)};
  owned.attributes.reserve(text.attributes.size());
  for (const auto& attribute : text.attributes)
    owned.attributes.push_back(
        {frame_range(attribute.range), static_cast<int>(attribute.type)});
  return owned;
}

rust::Vec<layout_data::FrameText> frame_texts(const std::vector<Text>& texts) {
  rust::Vec<layout_data::FrameText> owned;
  owned.reserve(texts.size());
  for (const auto& text : texts)
    owned.push_back(frame_text(text));
  return owned;
}

layout_data::FrameContent frame_content(const Context& context) {
  const auto& page = context.cinfo;
  return {
      .preedit = frame_text(context.preedit),
      .auxiliary = frame_text(context.aux),
      .current_page = page.currentPage,
      .total_pages = page.totalPages,
      .highlighted = page.highlighted,
      .last_page = page.is_last_page,
      .candidates = frame_texts(page.candies),
      .labels = frame_texts(page.labels),
      .comments = frame_texts(page.comments),
  };
}

layout_data::FrameStatus frame_status(const Status& status) {
  return {
      .schema_id = style_data::utf16_text(status.schema_id),
      .schema_name = style_data::utf16_text(status.schema_name),
      .ascii_mode = status.ascii_mode,
      .composing = status.composing,
      .disabled = status.disabled,
      .full_shape = status.full_shape,
      .icon_type = static_cast<int>(status.type),
  };
}

layout_data::FrameTextGeometry frame_text_geometry(
    const text_geometry& geometry) {
  return {frame_rect(geometry.bounds), frame_rect(geometry.before),
          frame_rect(geometry.highlighted), frame_rect(geometry.after)};
}

layout_data::FrameLayout frame_layout(const layout_result& layout) {
  layout_data::FrameLayout result{
      .size = {layout.size.cx, layout.size.cy},
      .content = frame_rect(layout.content),
      .highlight = frame_rect(layout.highlight),
      .status_icon = frame_rect(layout.status_icon),
      .previous_page = frame_rect(layout.previous_page),
      .next_page = frame_rect(layout.next_page),
      .preedit = frame_text_geometry(layout.preedit),
      .auxiliary = frame_text_geometry(layout.auxiliary),
      .preedit_range = frame_range(layout.preedit_range),
      .text_rounding = frame_corners(layout.text_rounding),
      .offset_x = layout.offset_x,
      .offset_y = layout.offset_y,
      .mark_width = layout.mark_width,
      .mark_height = layout.mark_height,
      .mark_gap = layout.mark_gap,
      .inline_preedit = layout.inline_preedit,
      .show_status_icon = layout.show_status_icon,
  };
  result.candidates.reserve(layout.candidates.size());
  for (const auto& candidate : layout.candidates)
    result.candidates.push_back(
        {frame_rect(candidate.bounds), frame_rect(candidate.label),
         frame_rect(candidate.text), frame_rect(candidate.comment),
         frame_corners(candidate.rounding)});
  return result;
}
RECT native_rect(layout_data::Rect r) {
  return {r.left, r.top, r.right, r.bottom};
}
corner_rounding native_corners(layout_data::Corners c) {
  return {c.top_left, c.bottom_left, c.top_right, c.bottom_right,
          c.hemispherical};
}
text_geometry native_geometry(const layout_data::FrameTextGeometry& t) {
  return {native_rect(t.bounds), native_rect(t.before),
          native_rect(t.highlighted), native_rect(t.after)};
}
layout_result native_layout(const layout_data::FrameLayout& r) {
  layout_result result{
      .size = {r.size.width, r.size.height},
      .content = native_rect(r.content),
      .highlight = native_rect(r.highlight),
      .status_icon = native_rect(r.status_icon),
      .previous_page = native_rect(r.previous_page),
      .next_page = native_rect(r.next_page),
      .preedit = native_geometry(r.preedit),
      .auxiliary = native_geometry(r.auxiliary),
      .preedit_range = {r.preedit_range.start, r.preedit_range.end,
                        r.preedit_range.cursor},
      .text_rounding = native_corners(r.text_rounding),
      .offset_x = r.offset_x,
      .offset_y = r.offset_y,
      .mark_width = r.mark_width,
      .mark_height = r.mark_height,
      .mark_gap = r.mark_gap,
      .inline_preedit = r.inline_preedit,
      .show_status_icon = r.show_status_icon};
  result.candidates.reserve(r.candidates.size());
  for (const auto& c : r.candidates)
    result.candidates.push_back({native_rect(c.bounds), native_rect(c.label),
                                 native_rect(c.text), native_rect(c.comment),
                                 native_corners(c.rounding)});
  return result;
}
}  // namespace

layout_data::FrameContent project_frame_content(const Context& context) {
  return frame_content(context);
}
layout_data::FrameStatus project_frame_status(const Status& status) {
  return frame_status(status);
}
namespace {
rust::Box<layout_data::CandidateFrame> snapshot(
    const frame_projection& native,
    bool in_server,
    const candidate_frame* previous) {
  auto content = frame_content(native.context);
  auto status = frame_status(native.status);
  auto layout = frame_layout(native.layout);
  if (previous && !(previous->native().style != native.style))
    return layout_data::make_candidate_frame_reusing_style(
        std::move(content), std::move(status), previous->model(),
        std::move(layout), native.revision, native.dpi_scale, in_server);
  return layout_data::make_candidate_frame(
      std::move(content), std::move(status),
      style_data::capture_style(native.style), std::move(layout),
      native.revision, native.dpi_scale, in_server);
}
}  // namespace

candidate_frame::candidate_frame(frame_projection projection,
                                 bool in_server,
                                 const candidate_frame* previous)
    : native_(std::move(projection)),
      model_(snapshot(native_, in_server, previous)) {
  native_.hidden = model_->hidden();
}

RECT candidate_hit_rect(const layout_data::FramePresentation& presentation,
                        int index) noexcept {
  if (index < 0 || static_cast<std::size_t>(index) >= presentation.hits.size())
    return {};
  const auto& rect = presentation.hits.at(static_cast<std::size_t>(index));
  return {rect.left, rect.top, rect.right, rect.bottom};
}

std::optional<candidate_frame> build_candidate_frame(
    Context context,
    Status status,
    UIStyle style,
    bool in_server,
    const RECT& work_area,
    layout_metrics& metrics,
    std::uint64_t revision,
    const candidate_frame* previous) {
  if (style.layout_type < UIStyle::LAYOUT_VERTICAL ||
      style.layout_type >= UIStyle::LAYOUT_TYPE_LAST)
    return std::nullopt;
  auto content = frame_content(context);
  auto native_status = frame_status(status);
  const bool reuse = previous && !(previous->native().style != style);
  const auto scale = metrics.dpi_scale();
  auto model = [&] {
    if (reuse) {
      auto measured = metrics.build_layout(content, native_status,
                                           previous->model().style(), style,
                                           frame_rect(work_area));
      return layout_data::make_candidate_frame_reusing_style(
          std::move(content), std::move(native_status), previous->model(),
          std::move(measured), revision, scale, in_server);
    }
    auto owned_style = style_data::capture_style(style);
    auto measured = metrics.build_layout(content, native_status, owned_style,
                                         style, frame_rect(work_area));
    return layout_data::make_candidate_frame(
        std::move(content), std::move(native_status), std::move(owned_style),
        std::move(measured), revision, scale, in_server);
  }();
  auto geometry = native_layout(model->layout());
  const auto hidden = model->hidden();
  return candidate_frame{
      frame_projection{std::move(context), std::move(status), std::move(style),
                       std::move(geometry), revision, hidden, scale},
      std::move(model)};
}
}  // namespace weasel
