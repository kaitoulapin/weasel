#include "candidate_renderer.h"
#include "d2d.h"

#include <array>
#include <concepts>
#include <filesystem>
#include <resource.h>

import weasel.geometry;
import weasel.log;

namespace weasel {
namespace {
constexpr std::uint32_t alpha_mask = 0xff000000u;
constexpr std::uint32_t rgb_mask = 0x00ffffffu;
constexpr double mark_max_fraction = 0.618;
constexpr std::size_t label_capacity = 128;

std::wstring format_candidate_label(const std::wstring& label,
                                    const wchar_t* format) {
  std::array<wchar_t, label_capacity> buffer{};
  // Preserve the existing printf-style user-configured label format.
  // NOLINTNEXTLINE(cppcoreguidelines-pro-type-vararg)
  swprintf_s(buffer.data(), buffer.size(), format, label.c_str());
  return std::wstring(buffer.data());
}
}  // namespace

HICON candidate_renderer::icon_slot::resolve(const std::wstring& file,
                                             UINT fallback) {
  if (path != file || (!shared && !owned)) {
    path = file;
    owned.reset();
    shared = nullptr;
    const int size = GetSystemMetrics(SM_CXICON);
    const auto instance = GetModuleHandleW(nullptr);
    if (!file.empty() && std::filesystem::exists(std::filesystem::path(file))) {
      owned.reset(static_cast<HICON>(LoadImageW(
          instance, file.c_str(), IMAGE_ICON, size, size, LR_LOADFROMFILE)));
    } else {
      shared =
          static_cast<HICON>(LoadImageW(instance, MAKEINTRESOURCEW(fallback),
                                        IMAGE_ICON, size, size, LR_SHARED));
    }
  }
  return owned ? owned.get() : shared;
}

HICON candidate_renderer::status_icon(const Status& status,
                                      const UIStyle& style) {
  // Shared system icons are borrowed; only LR_LOADFROMFILE icons are destroyed.
  const auto ascii = ascii_.resolve(style.current_ascii_icon, IDI_EN);
  const auto chinese = chinese_.resolve(style.current_zhung_icon, IDI_ZH);
  const auto full = full_.resolve(style.current_full_icon, IDI_FULL_SHAPE);
  const auto half = half_.resolve(style.current_half_icon, IDI_HALF_SHAPE);
  const auto disabled = disabled_.resolve({}, IDI_RELOAD);
  return status.disabled         ? disabled
         : status.ascii_mode     ? ascii
         : status.type == SCHEMA ? chinese
         : status.full_shape     ? full
                                 : half;
}

class candidate_renderer::paint_pass {
 public:
  paint_pass(candidate_renderer& renderer,
             D2D& device,
             const candidate_frame& frame,
             bool reversed,
             int hover_index,
             float bar_scale)
      : renderer_(renderer),
        device_(device),
        frame_(frame),
        layout_(frame.layout),
        offsets_(calculate_offsets(frame, frame.dpi_scale, reversed)),
        reversed_(reversed),
        hover_index_(hover_index),
        bar_scale_(bar_scale) {}
  bool draw();
  ~paint_pass() = default;
  paint_pass(const paint_pass&) = delete;
  paint_pass& operator=(const paint_pass&) = delete;
  paint_pass(paint_pass&&) = delete;
  paint_pass& operator=(paint_pass&&) = delete;

 private:
  void draw_preedit(const Text& text, bool is_preedit);
  void draw_candidates();
  void draw_text(const RECT& rc,
                 const std::wstring& text,
                 size_t cch,
                 uint32_t color,
                 PtTextFormat& format);
  void draw_highlight(const RECT& rect,
                      int radius,
                      uint32_t border,
                      uint32_t back_color,
                      uint32_t shadow_color,
                      uint32_t border_color,
                      const corner_rounding& rounding);
  template <std::integral T>
  [[nodiscard]] int scale(T value) const noexcept {
    return static_cast<int>(static_cast<float>(value) * frame_.dpi_scale);
  }
  [[nodiscard]] static bool transparent(std::uint32_t color) noexcept {
    return (color & alpha_mask) == 0;
  }
  [[nodiscard]] static bool not_transparent(std::uint32_t color) noexcept {
    return !transparent(color);
  }
  [[nodiscard]] static std::uint32_t half_alpha(std::uint32_t color) noexcept {
    return (((color & alpha_mask) >> 1) & alpha_mask) | (color & rgb_mask);
  }
  RECT hit_rect(int index) const {
    return candidate_hit_rect(frame_, offsets_, frame_.dpi_scale, index);
  }
  // Scoped, non-movable borrow of one frame and its rendering device.
  // NOLINTBEGIN(cppcoreguidelines-avoid-const-or-ref-data-members)
  candidate_renderer& renderer_;
  D2D& device_;
  const candidate_frame& frame_;
  const layout_result& layout_;
  const frame_offsets offsets_;
  const bool reversed_;
  const int hover_index_;
  const float bar_scale_;
  // NOLINTEND(cppcoreguidelines-avoid-const-or-ref-data-members)
};

bool candidate_renderer::draw(D2D& device,
                              const candidate_frame& frame,
                              bool reversed,
                              int hover_index,
                              float bar_scale) {
  paint_pass pass(*this, device, frame, reversed, hover_index, bar_scale);
  return pass.draw();
}

bool candidate_renderer::paint_pass::draw() {
  if (IsLoaderLockHeld())
    return false;
  if (!device_.IsReady()) {
    device_.InitDirect2D();
    if (!device_.IsReady())
      return false;
  }
  auto hr = device_.direct3dDevice
                ? device_.direct3dDevice->GetDeviceRemovedReason()
                : DXGI_ERROR_DEVICE_REMOVED;
  if (FAILED(hr)) {
    weasel::debug_stream() << weasel::hresult_to_string(hr);
    device_.InitDirect2D();
    if (!device_.IsReady())
      return false;
  }
  device_.dc->BeginDraw();
  auto end_draw = wil::scope_exit([&] { device_.dc->EndDraw(); });
  device_.dc->Clear(D2D1::ColorF({0.0f, 0.0f, 0.0f, 0.0f}));
  if (!frame_.hidden) {
    const bool should_draw_background =
        ((!frame_.context.empty() && !frame_.style.inline_preedit) ||
         (frame_.style.inline_preedit &&
          (frame_.count() || !frame_.context.aux.empty())));
    if (should_draw_background) {
      const RECT& rc = layout_.content;
      corner_rounding rounding;
      draw_highlight(rc, scale(frame_.style.round_corner_ex),
                     scale(frame_.style.border), frame_.style.back_color,
                     frame_.style.shadow_color, frame_.style.border_color,
                     rounding);
    }
    if (!layout_.inline_preedit && !frame_.context.preedit.empty()) {
      draw_preedit(frame_.context.preedit, true);
    }
    if (!frame_.context.aux.empty()) {
      draw_preedit(frame_.context.aux, false);
    }
    if (frame_.count()) {
      draw_candidates();
    }
    if (layout_.show_status_icon) {
      ComPtr<ID2D1Bitmap1> icon_bitmap;
      const auto ico = renderer_.status_icon(frame_.status, frame_.style);
      const HRESULT icon_result =
          device_.GetCachedBmpFromIcon(ico, icon_bitmap);
      // Draw the bitmap
      if (SUCCEEDED(icon_result) && icon_bitmap) {
        auto icon_rect = layout_.status_icon;
        if (reversed_)
          ::OffsetRect(&icon_rect, 0, offsets_.preedit);
        const D2D1_RECT_F icon_rect_f =
            D2D1::RectF(static_cast<float>(icon_rect.left),
                        static_cast<float>(icon_rect.top),
                        static_cast<float>(icon_rect.right),
                        static_cast<float>(icon_rect.bottom));
        device_.dc->DrawBitmap(icon_bitmap.Get(), icon_rect_f);
      }
    }
  }

  end_draw.release();
  const auto end_result = device_.dc->EndDraw();
  if (FAILED(end_result)) {
    weasel::debug_stream() << "EndDraw failed: "
                           << weasel::hresult_to_string(end_result);
    DeviceResources::Get().Reset();
    device_.InitDirect2D();
    return false;
  }
  // Make the swap chain available to the composition engine
  const HRESULT present_result = device_.swapChain->Present(1, 0);  // sync
  if (present_result == DXGI_ERROR_DEVICE_REMOVED ||
      present_result == DXGI_ERROR_DEVICE_RESET) {
    weasel::debug_stream() << "Device lost during Present: "
                           << weasel::hresult_to_string(present_result);
    DeviceResources::Get().Reset();
    device_.InitDirect2D();
    return false;
  } else if (FAILED(present_result)) {
    weasel::debug_stream() << "Present failed: "
                           << weasel::hresult_to_string(present_result);
    DeviceResources::Get().Reset();
    device_.InitDirect2D();
    return false;
  }
  return true;
}

void candidate_renderer::paint_pass::draw_preedit(const Text& text,
                                                  bool is_preedit) {
  std::wstring const& t = text.str;
  PtTextFormat& format = device_.pPreeditFormat;

  if (!t.empty()) {
    const TextRange& range = layout_.preedit_range;
    if (range.start >= 0 && range.start < range.end &&
        static_cast<std::size_t>(range.end) <= t.length()) {
      auto before_str = t.substr(0, range.start);
      auto hilited_str = t.substr(range.start, range.end - range.start);
      auto after_str = t.substr(range.end);

      // Use precomputed rectangles - make copies when we need to modify them
      RECT rc_before =
          is_preedit ? layout_.preedit.before : layout_.auxiliary.before;
      RECT rc_hi = is_preedit ? layout_.preedit.highlighted
                              : layout_.auxiliary.highlighted;
      RECT rc_after =
          is_preedit ? layout_.preedit.after : layout_.auxiliary.after;

      // Apply reversed_ offset if needed
      if (reversed_) {
        const int offset_y = is_preedit ? offsets_.preedit : offsets_.auxiliary;
        ::OffsetRect(&rc_before, 0, offset_y);
        ::OffsetRect(&rc_hi, 0, offset_y);
        ::OffsetRect(&rc_after, 0, offset_y);
      }

      const auto padx = scale(frame_.style.hilite_padding_x);
      const auto pady = scale(frame_.style.hilite_padding_y);

      if (range.start > 0 && !rect_is_null(rc_before)) {
        draw_text(rc_before, before_str, before_str.length(),
                  frame_.style.text_color, format);
      }
      if (!rect_is_null(rc_hi)) {
        // zzz[yyy]
        RECT rc_hib = rc_hi;
        ::InflateRect(&rc_hib, padx, pady);
        const corner_rounding& rounding = layout_.text_rounding;
        draw_highlight(rc_hib, scale(frame_.style.round_corner),
                       scale(frame_.style.border),
                       frame_.style.hilited_back_color,
                       frame_.style.hilited_shadow_color, 0, rounding);
        draw_text(rc_hi, hilited_str, hilited_str.length(),
                  frame_.style.hilited_text_color, format);
      }
      if (range.end < static_cast<int>(t.length()) && !rect_is_null(rc_after)) {
        // zzz[yyy]xxx
        draw_text(rc_after, after_str, after_str.length(),
                  frame_.style.text_color, format);
      }
    } else {
      // No highlighted text, use the base rectangle from layout
      RECT text_rect =
          is_preedit ? layout_.preedit.bounds : layout_.auxiliary.bounds;

      // Apply reversed_ offset if needed
      if (reversed_) {
        const int offset_y = is_preedit ? offsets_.preedit : offsets_.auxiliary;
        ::OffsetRect(&text_rect, 0, offset_y);
      }

      draw_text(text_rect, t, t.length(), frame_.style.text_color, format);
    }
    if (frame_.count() && !frame_.style.inline_preedit &&
        not_transparent(frame_.style.prevpage_color) &&
        not_transparent(frame_.style.nextpage_color)) {
      const std::wstring pre = L"<";
      const std::wstring next = L">";
      RECT prc = layout_.previous_page;
      if (reversed_)
        ::OffsetRect(&prc, 0, offsets_.preedit);
      // clickable color / disabled color
      int color = frame_.context.cinfo.currentPage ? frame_.style.prevpage_color
                                                   : frame_.style.text_color;
      draw_text(prc, pre, pre.length(), color, format);

      RECT nrc = layout_.next_page;
      if (reversed_)
        ::OffsetRect(&nrc, 0, offsets_.preedit);
      // clickable color / disabled color
      color = frame_.context.cinfo.is_last_page ? frame_.style.text_color
                                                : frame_.style.nextpage_color;
      draw_text(nrc, next, next.length(), color, format);
    }
  }
}

void candidate_renderer::paint_pass::draw_candidates() {
  if (frame_.count() <= 0)
    return;
  const int highlighted = (frame_.context.cinfo.highlighted >= 0 &&
                           frame_.context.cinfo.highlighted < frame_.count())
                              ? frame_.context.cinfo.highlighted
                              : -1;
  const std::vector<Text>& candidates(frame_.context.cinfo.candies);
  const std::vector<Text>& comments(frame_.context.cinfo.comments);
  const std::vector<Text>& labels(frame_.context.cinfo.labels);
  PtTextFormat& candidate_format = device_.pTextFormat;
  PtTextFormat& label_format = device_.pLabelFormat;
  PtTextFormat& comment_format = device_.pCommentFormat;
  const auto padx = scale(frame_.style.hilite_padding_x);
  const auto pady = scale(frame_.style.hilite_padding_y);
  const auto highlight_candidate =
      [&](int i, uint32_t back_color, uint32_t shadow_color,
          uint32_t border_color, uint32_t border = 0) {
        auto rect = hit_rect(i);
        const corner_rounding& rounding =
            layout_.candidates.at(static_cast<std::size_t>(i)).rounding;
        draw_highlight(rect, scale(frame_.style.round_corner), scale(border),
                       back_color, shadow_color, border_color, rounding);
      };
  for (auto i = 0; i < frame_.count(); i++) {
    if (i == hover_index_)
      continue;
    const bool hilited = (i == highlighted);
    const int shadow_color = hilited
                                 ? frame_.style.hilited_candidate_shadow_color
                                 : frame_.style.candidate_shadow_color;
    if (not_transparent(shadow_color))
      highlight_candidate(i, 0, shadow_color, 0);
  }
  if (hover_index_ >= 0 && hover_index_ < frame_.count()) {
    highlight_candidate(
        hover_index_, half_alpha(frame_.style.hilited_candidate_back_color),
        half_alpha(frame_.style.hilited_candidate_shadow_color),
        half_alpha(frame_.style.hilited_candidate_border_color));
  }
  // draw highlighted background and text
  const auto draw_candidate_text = [&](int i, const std::vector<Text>& texts,
                                       int color, PtTextFormat& text_format,
                                       RECT rc) {
    if (i < 0 || i >= (int)texts.size())
      return;
    const auto& text = texts.at(static_cast<std::size_t>(i)).str;
    if (transparent(color) || rect_is_null(rc) || text.empty() ||
        !text_format.Get())
      return;
    if (reversed_)
      ::OffsetRect(&rc, 0, offsets_.candidates.at(static_cast<std::size_t>(i)));
    draw_text(rc, text, text.length(), color, text_format);
  };
  for (auto i = 0; i < frame_.count(); i++) {
    const bool hilited = (i == highlighted);
    const int label_text_color = hilited ? frame_.style.hilited_label_text_color
                                         : frame_.style.label_text_color;
    const int candidate_text_color =
        hilited ? frame_.style.hilited_candidate_text_color
                : frame_.style.candidate_text_color;
    const int comment_text_color = hilited
                                       ? frame_.style.hilited_comment_text_color
                                       : frame_.style.comment_text_color;
    const int back_color = hilited ? frame_.style.hilited_candidate_back_color
                                   : frame_.style.candidate_back_color;
    const int border_color = hilited
                                 ? frame_.style.hilited_candidate_border_color
                                 : frame_.style.candidate_border_color;
    highlight_candidate(i, back_color, 0, border_color, frame_.style.border);
    if (i >= 0 && i < (int)labels.size()) {
      auto rc = layout_.candidates.at(static_cast<std::size_t>(i)).label;
      auto label =
          format_candidate_label(labels.at(static_cast<std::size_t>(i)).str,
                                 frame_.style.label_text_format.c_str());
      if (!transparent(label_text_color) && !rect_is_null(rc) &&
          !label.empty() && label_format.Get()) {
        if (reversed_)
          ::OffsetRect(&rc, 0,
                       offsets_.candidates.at(static_cast<std::size_t>(i)));
        draw_text(rc, label, label.length(), label_text_color, label_format);
      }
    }
    draw_candidate_text(
        i, candidates, candidate_text_color, candidate_format,
        layout_.candidates.at(static_cast<std::size_t>(i)).text);
    draw_candidate_text(
        i, comments, comment_text_color, comment_format,
        layout_.candidates.at(static_cast<std::size_t>(i)).comment);
  }
  // draw highlight mark
  if (not_transparent(frame_.style.hilited_mark_color) && highlighted >= 0) {
    RECT rc = hit_rect(highlighted);
    if (!frame_.style.mark_text.empty()) {
      const int vgap =
          layout_.mark_height ? (rect_height(rc) - layout_.mark_height) / 2 : 0;
      const int hgap =
          layout_.mark_width ? (rect_width(rc) - layout_.mark_width) / 2 : 0;
      RECT mark_rect{};
      if (frame_.style.layout_type == UIStyle::LAYOUT_VERTICAL_TEXT ||
          frame_.style.layout_type == UIStyle::LAYOUT_VERTICAL_TEXT_FULLSCREEN)
        mark_rect = RECT(rc.left + hgap, rc.top + pady,
                         rc.left + hgap + layout_.mark_width,
                         rc.top + pady + layout_.mark_height);
      else
        mark_rect = RECT(rc.left + padx, rc.top + vgap,
                         rc.left + padx + layout_.mark_width, rc.bottom - vgap);
      draw_text(mark_rect, frame_.style.mark_text,
                frame_.style.mark_text.length(),
                frame_.style.hilited_mark_color, candidate_format);
    } else {
      int height =
          min_value(rect_height(rc) - pady * 2,
                    rect_height(rc) - scale(frame_.style.round_corner) * 2);
      int width =
          min_value(rect_width(rc) - padx * 2,
                    rect_width(rc) - scale(frame_.style.round_corner) * 2);
      width = min_value(width,
                        static_cast<int>(rect_width(rc) * mark_max_fraction));
      height = min_value(height,
                         static_cast<int>(rect_height(rc) * mark_max_fraction));
      if (bar_scale_ != 1.0f) {
        width = static_cast<int>(static_cast<float>(width) * bar_scale_);
        height = static_cast<int>(static_cast<float>(height) * bar_scale_);
      }

      RECT mark_rect{};
      int mark_radius{};
      if (frame_.style.layout_type == UIStyle::LAYOUT_VERTICAL_TEXT ||
          frame_.style.layout_type ==
              UIStyle::LAYOUT_VERTICAL_TEXT_FULLSCREEN) {
        int x = rc.left + (rect_width(rc) - width) / 2;
        mark_rect = RECT(x, rc.top, x + width, rc.top + layout_.mark_height);
        mark_radius = rect_height(mark_rect) / 2;
      } else {
        int y = rc.top + (rect_height(rc) - height) / 2;
        mark_rect = RECT(rc.left, y, rc.left + layout_.mark_width, y + height);
        mark_radius = rect_width(mark_rect) / 2;
      }
      corner_rounding rounding;
      draw_highlight(mark_rect, mark_radius, 0, frame_.style.hilited_mark_color,
                     0, 0, rounding);
    }
  }
}

void candidate_renderer::paint_pass::draw_text(const RECT& rc,
                                               const std::wstring& text,
                                               size_t cch,
                                               uint32_t color,
                                               PtTextFormat& format) {
  if (!format.Get() || !device_.m_pWriteFactory)
    return;
  device_.SetBrushColor(color);

  ComPtr<IDWriteTextLayout> text_layout;
  HRESULT hr = device_.CreateTextLayout(
      text, cch, format, static_cast<float>(rect_width(rc)),
      static_cast<float>(rect_height(rc)), text_layout);
  if (FAILED(hr) || !text_layout)
    return;
  if (frame_.style.layout_type == UIStyle::LAYOUT_VERTICAL_TEXT ||
      frame_.style.layout_type == UIStyle::LAYOUT_VERTICAL_TEXT_FULLSCREEN) {
    const DWRITE_FLOW_DIRECTION flow =
        frame_.style.vertical_text_left_to_right
            ? DWRITE_FLOW_DIRECTION_LEFT_TO_RIGHT
            : DWRITE_FLOW_DIRECTION_RIGHT_TO_LEFT;
    text_layout->SetReadingDirection(DWRITE_READING_DIRECTION_TOP_TO_BOTTOM);
    text_layout->SetFlowDirection(flow);
  } else {
    text_layout->SetReadingDirection(DWRITE_READING_DIRECTION_LEFT_TO_RIGHT);
    text_layout->SetFlowDirection(DWRITE_FLOW_DIRECTION_TOP_TO_BOTTOM);
  }
  float offset_x = static_cast<float>(rc.left);
  float offset_y = static_cast<float>(rc.top);

  if (frame_.style.layout_type != UIStyle::LAYOUT_HORIZONTAL &&
      frame_.style.layout_type != UIStyle::LAYOUT_HORIZONTAL_FULLSCREEN) {
    DWRITE_OVERHANG_METRICS overhang{};
    text_layout->GetOverhangMetrics(&overhang);
    if (frame_.style.layout_type != UIStyle::LAYOUT_VERTICAL_TEXT &&
        frame_.style.layout_type != UIStyle::LAYOUT_VERTICAL_TEXT_FULLSCREEN &&
        overhang.left > 0)
      offset_x += overhang.left;
    if ((frame_.style.layout_type == UIStyle::LAYOUT_VERTICAL_TEXT ||
         frame_.style.layout_type ==
             UIStyle::LAYOUT_VERTICAL_TEXT_FULLSCREEN) &&
        overhang.top > 0)
      offset_y += overhang.top;
  }

  device_.DrawTextLayout(text_layout, offset_x, offset_y, color);
}

void candidate_renderer::paint_pass::draw_highlight(
    const RECT& rect,
    int radius,
    uint32_t border,
    uint32_t back_color,
    uint32_t shadow_color,
    uint32_t border_color,
    const corner_rounding& rounding) {
  float paint_radius = static_cast<float>(radius);
  if (rounding.hemispherical)
    paint_radius = static_cast<float>(scale(frame_.style.round_corner_ex)) -
                   static_cast<float>(scale(border)) / 2;
  // draw shadow
  if (not_transparent(shadow_color) && scale(frame_.style.shadow_radius))
    device_.FillGeometry(rect, shadow_color,
                         static_cast<uint32_t>(paint_radius), rounding, true);
  // draw back color
  if (not_transparent(back_color))
    device_.FillGeometry(rect, back_color, static_cast<uint32_t>(paint_radius),
                         rounding);
  // draw border
  if (not_transparent(border_color) && border) {
    const float half_border = -static_cast<float>(border) / 2;
    ComPtr<ID2D1PathGeometry> geometry;
    if (FAILED(device_.CreateRoundedRectanglePath(
            rect, paint_radius + half_border, rounding, geometry)) ||
        !geometry)
      return;
    device_.SetBrushColor(border_color);
    device_.dc->DrawGeometry(geometry.Get(), device_.m_pBrush.Get(),
                             static_cast<float>(border));
  }
}

}  // namespace weasel
