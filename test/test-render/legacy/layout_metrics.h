#pragma once

#include "layout_types.h"
#include "weasel_layout_bridge.h"
#include "weasel_style_bridge.h"
#include <windows.h>
#include <WeaselIPCData.h>
#include <string>

namespace weasel {
[[nodiscard]] constexpr bool is_fullscreen_layout(UIStyle::LayoutType layout) {
  return layout == UIStyle::LAYOUT_VERTICAL_FULLSCREEN ||
         layout == UIStyle::LAYOUT_HORIZONTAL_FULLSCREEN ||
         layout == UIStyle::LAYOUT_VERTICAL_TEXT_FULLSCREEN;
}

[[nodiscard]] constexpr bool uses_automatic_line_box(const UIStyle& style) {
  if (style.linespacing && style.baseline)
    return false;
  switch (style.layout_type) {
    case UIStyle::LAYOUT_VERTICAL:
    case UIStyle::LAYOUT_HORIZONTAL:
    case UIStyle::LAYOUT_VERTICAL_FULLSCREEN:
    case UIStyle::LAYOUT_HORIZONTAL_FULLSCREEN:
      return true;
    default:
      return false;
  }
}

enum class text_role { preedit, label, candidate, comment, mark };

struct font_points {
  int label{};
  int candidate{};
  int comment{};
};

// Layout sees measured values and font sizing only, never COM pointers,
// swapchains, HWNDs or renderer resources.
class layout_metrics {
 public:
  layout_metrics() = default;
  virtual ~layout_metrics() = default;
  layout_metrics(const layout_metrics&) = delete;
  layout_metrics& operator=(const layout_metrics&) = delete;
  layout_metrics(layout_metrics&&) = delete;
  layout_metrics& operator=(layout_metrics&&) = delete;
  [[nodiscard]] virtual layout_data::FrameLayout build_layout(
      const layout_data::FrameContent& content,
      const layout_data::FrameStatus& status,
      const style_data::Style& style,
      const UIStyle& native_style,
      layout_data::Rect work_area);
  [[nodiscard]] virtual float dpi_scale() const noexcept = 0;
  [[nodiscard]] virtual int status_icon_size() const noexcept = 0;
  [[nodiscard]] virtual SIZE measure(const std::wstring& text,
                                     text_role role) = 0;
  [[nodiscard]] virtual int minimum_column_width(text_role role) = 0;
  [[nodiscard]] virtual text_line_metrics line_metrics(
      text_role role) const = 0;
  [[nodiscard]] virtual font_points current_font_points() const = 0;
  virtual void resize_fonts(const UIStyle& style, font_points points) = 0;
  [[nodiscard]] virtual bool highlight_overflow(const RECT& background,
                                                const RECT& highlight,
                                                int background_radius,
                                                int highlight_radius) = 0;
};
}  // namespace weasel
