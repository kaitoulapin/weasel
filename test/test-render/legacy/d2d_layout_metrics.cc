#include "d2d_layout_metrics.h"
#include "weasel_panel_bridge.h"

namespace weasel {
layout_data::FrameLayout d2d_layout_metrics::build_layout(
    const layout_data::FrameContent& content,
    const layout_data::FrameStatus& status,
    const style_data::Style& style,
    const ui_style&,
    layout_data::Rect work_area) {
  return device_.BuildLayout(content, status, style, work_area,
                             status_icon_size());
}

float d2d_layout_metrics::dpi_scale() const noexcept {
  return device_.m_dpiScaleLayout;
}

int d2d_layout_metrics::status_icon_size() const noexcept {
  static const int icon_size = panel::icon_size();
  return icon_size;
}

PtTextFormat& d2d_layout_metrics::format(text_role role) const {
  switch (role) {
    case text_role::label:
      return device_.pLabelFormat;
    case text_role::candidate:
    case text_role::mark:
      return device_.pTextFormat;
    case text_role::comment:
      return device_.pCommentFormat;
    case text_role::preedit:
      return device_.pPreeditFormat;
  }
  return device_.pPreeditFormat;
}

SIZE d2d_layout_metrics::measure(const std::wstring& text, text_role role) {
  SIZE size{};
  device_.GetTextSize(text, text.length(), format(role), &size);
  return size;
}

int d2d_layout_metrics::minimum_column_width(text_role role) {
  return device_.GetMinimumColumnWidth(format(role));
}

text_line_metrics d2d_layout_metrics::line_metrics(text_role role) const {
  return device_.GetLineMetrics(format(role));
}

font_points d2d_layout_metrics::current_font_points() const {
  const auto points = [&](text_role role) {
    const auto& value = format(role);
    return value ? static_cast<int>(value->GetFontSize() /
                                    device_.m_dpiScaleFontPoint)
                 : 0;
  };
  return {points(text_role::label), points(text_role::candidate),
          points(text_role::comment)};
}

void d2d_layout_metrics::resize_fonts(const ui_style& style,
                                      font_points points) {
  device_.InitFontFormats(style.label_font_face, points.label, style.font_face,
                          points.candidate, style.comment_font_face,
                          points.comment);
}

RECT monitor_work_area(const RECT& position) {
  const auto area = panel::monitor_area(
      {position.left, position.top, position.right, position.bottom});
  return {area.work.left, area.work.top, area.work.right, area.work.bottom};
}

bool d2d_layout_metrics::highlight_overflow(const RECT& background,
                                            const RECT& rc,
                                            int background_radius,
                                            int highlight_radius) {
  // NOLINTNEXTLINE(cppcoreguidelines-pro-type-reinterpret-cast)
  const auto factory = reinterpret_cast<std::size_t>(device_.d2Factory.Get());
  return graphics::highlight_overflow(
      factory,
      {background.left, background.top, background.right, background.bottom},
      {rc.left, rc.top, rc.right, rc.bottom}, background_radius,
      highlight_radius);
}

}  // namespace weasel
