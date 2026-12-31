#pragma once

#include "layout_metrics.h"
#include "d2d.h"

namespace weasel {
class d2d_layout_metrics final : public layout_metrics {
 public:
  explicit d2d_layout_metrics(D2D& device) : device_(device) {}
  layout_data::FrameLayout build_layout(
      const layout_data::FrameContent& content,
      const layout_data::FrameStatus& status,
      const style_data::Style& style,
      const ui_style&,
      layout_data::Rect work_area) override;
  float dpi_scale() const noexcept override;
  int status_icon_size() const noexcept override;
  SIZE measure(const std::wstring& text, text_role role) override;
  int minimum_column_width(text_role role) override;
  text_line_metrics line_metrics(text_role role) const override;
  font_points current_font_points() const override;
  void resize_fonts(const ui_style& style, font_points points) override;
  bool highlight_overflow(const RECT& background,
                          const RECT& highlight,
                          int background_radius,
                          int highlight_radius) override;

 private:
  PtTextFormat& format(text_role role) const;
  // Scoped non-movable measurement adapter; the device outlives it.
  D2D& device_;  // NOLINT(cppcoreguidelines-avoid-const-or-ref-data-members)
};
[[nodiscard]] RECT monitor_work_area(const RECT& position);
}  // namespace weasel
