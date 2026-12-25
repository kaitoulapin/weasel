#include "d2d_layout_metrics.h"

import weasel.log;

namespace weasel {
namespace {
// Preserve the existing system icon size used by the layout algorithms.
const int icon_size = GetSystemMetrics(SM_CXICON);
}  // namespace

float d2d_layout_metrics::dpi_scale() const noexcept {
  return device_.m_dpiScaleLayout;
}

int d2d_layout_metrics::status_icon_size() const noexcept {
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
  const bool reserve_cell_width =
      role == text_role::candidate || role == text_role::comment;
  device_.GetTextSize(text, text.length(), format(role), &size,
                      reserve_cell_width);
  return size;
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

void d2d_layout_metrics::resize_fonts(const UIStyle& style,
                                      font_points points) {
  device_.InitFontFormats(style.label_font_face, points.label, style.font_face,
                          points.candidate, style.comment_font_face,
                          points.comment);
}

RECT monitor_work_area(const RECT& position) {
  RECT result{};
  const auto monitor = MonitorFromRect(&position, MONITOR_DEFAULTTONEAREST);
  MONITORINFO info{sizeof(info)};
  if (monitor && GetMonitorInfo(monitor, &info))
    result = info.rcWork;
  return result;
}

bool d2d_layout_metrics::highlight_overflow(const RECT& background,
                                            const RECT& rc,
                                            int background_radius,
                                            int highlight_radius) {
  if (!device_.d2Factory)
    return false;
  ComPtr<ID2D1PathGeometry> background_path;
  weasel::check_hresult(device_.CreateRoundedRectanglePath(
      background, static_cast<float>(background_radius), corner_rounding(),
      background_path));
  if (!background_path)
    return false;
  // check if the center of arcs is out of background
  constexpr float arc_center_inset = 0.414213562f;
  const auto offset = static_cast<float>(highlight_radius) * arc_center_inset;
  D2D1_POINT_2F lt = D2D1::Point2F(static_cast<float>(rc.left) + offset,
                                   static_cast<float>(rc.top) + offset);
  D2D1_POINT_2F lb = D2D1::Point2F(static_cast<float>(rc.left) + offset,
                                   static_cast<float>(rc.bottom) - offset);
  D2D1_POINT_2F rb = D2D1::Point2F(static_cast<float>(rc.right) - offset,
                                   static_cast<float>(rc.bottom) - offset);
  D2D1_POINT_2F rt = D2D1::Point2F(static_cast<float>(rc.right) - offset,
                                   static_cast<float>(rc.top) + offset);
  static const D2D1_MATRIX_3X2_F identity = D2D1::Matrix3x2F::Identity();
  static const float flattening_tolerance = 1.0f;
  BOOL inside = FALSE;
  background_path->FillContainsPoint(lt, &identity, flattening_tolerance,
                                     &inside);
  if (!inside)
    return true;
  background_path->FillContainsPoint(lb, &identity, flattening_tolerance,
                                     &inside);
  if (!inside)
    return true;
  background_path->FillContainsPoint(rb, &identity, flattening_tolerance,
                                     &inside);
  if (!inside)
    return true;
  background_path->FillContainsPoint(rt, &identity, flattening_tolerance,
                                     &inside);
  if (!inside)
    return true;
  // check if the rc out of background
  return (rc.left <= background.left || rc.right >= background.right ||
          rc.top <= background.top || rc.bottom >= background.bottom);
}

}  // namespace weasel
