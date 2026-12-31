#pragma once
#include "layout_metrics.h"
#include "weasel_layout_bridge.h"

namespace weasel::render {
// Stack-scoped bridge only; no raw ownership or native callback escapes.
class MetricsAdapter final {
 public:
  MetricsAdapter(layout_metrics& metrics, const ui_style& style)
      : metrics_(metrics), style_(style) {}
  float dpi_scale() const noexcept { return metrics_.dpi_scale(); }
  std::int32_t status_icon_size() const noexcept {
    return metrics_.status_icon_size();
  }
  layout_data::Extent measure(rust::Slice<const std::uint16_t> text,
                              std::uint8_t role) const;
  std::int32_t minimum_column_width(std::uint8_t role) const;
  layout_data::LineMetrics line_metrics(std::uint8_t role) const;
  layout_data::FontSizes current_font_points() const;
  void resize_fonts(layout_data::FontSizes points) const;
  bool highlight_overflow(layout_data::Rect background,
                          layout_data::Rect highlight,
                          std::int32_t background_radius,
                          std::int32_t highlight_radius) const;

 private:
  layout_metrics& metrics_;
  const ui_style& style_;
};
}  // namespace weasel::render
