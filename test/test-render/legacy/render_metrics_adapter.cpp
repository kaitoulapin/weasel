#include "render_metrics_adapter.h"
#include "weasel_render_bridge.h"

namespace weasel::render {
namespace {
text_role role_from_id(std::uint8_t role) noexcept {
  switch (role) {
    case 1:
      return text_role::label;
    case 2:
      return text_role::candidate;
    case 3:
      return text_role::comment;
    case 4:
      return text_role::mark;
    default:
      return text_role::preedit;
  }
}
RECT as_rect(layout_data::Rect r) noexcept {
  return {r.left, r.top, r.right, r.bottom};
}
}  // namespace
layout_data::Extent MetricsAdapter::measure(
    rust::Slice<const std::uint16_t> text,
    std::uint8_t role) const {
  const std::wstring native(text.begin(), text.end());
  const auto size = metrics_.measure(native, role_from_id(role));
  return {size.cx, size.cy};
}
std::int32_t MetricsAdapter::minimum_column_width(std::uint8_t role) const {
  return metrics_.minimum_column_width(role_from_id(role));
}
layout_data::LineMetrics MetricsAdapter::line_metrics(std::uint8_t role) const {
  const auto line = metrics_.line_metrics(role_from_id(role));
  return {line.height, line.baseline};
}
layout_data::FontSizes MetricsAdapter::current_font_points() const {
  const auto points = metrics_.current_font_points();
  return {points.label, points.candidate, points.comment};
}
void MetricsAdapter::resize_fonts(layout_data::FontSizes points) const {
  metrics_.resize_fonts(style_,
                        {points.label, points.candidate, points.comment});
}
bool MetricsAdapter::highlight_overflow(layout_data::Rect background,
                                        layout_data::Rect highlight,
                                        std::int32_t background_radius,
                                        std::int32_t highlight_radius) const {
  return metrics_.highlight_overflow(as_rect(background), as_rect(highlight),
                                     background_radius, highlight_radius);
}
}  // namespace weasel::render

namespace weasel {
layout_data::FrameLayout layout_metrics::build_layout(
    const layout_data::FrameContent& content,
    const layout_data::FrameStatus& status,
    const style_data::Style& style,
    const ui_style& native_style,
    layout_data::Rect work_area) {
  const render::MetricsAdapter adapter(*this, native_style);
  return render::build_layout(content, status, style, work_area, adapter);
}
}  // namespace weasel
