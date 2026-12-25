#include "candidate_renderer.h"
#include "d2d.h"

#include <array>
#include <filesystem>
#include <resource.h>

import weasel.geometry;
import weasel.log;
import weasel.style.snapshot;

namespace weasel {
namespace {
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

HICON candidate_renderer::status_icon(layout_data::IconRole role,
                                      const style_data::Style& style) {
  // Shared system icons are borrowed; only LR_LOADFROMFILE icons are destroyed.
  const auto ascii =
      ascii_.resolve(style_data::wide_text(style.current_ascii_icon), IDI_EN);
  const auto chinese =
      chinese_.resolve(style_data::wide_text(style.current_zhung_icon), IDI_ZH);
  const auto full = full_.resolve(
      style_data::wide_text(style.current_full_icon), IDI_FULL_SHAPE);
  const auto half = half_.resolve(
      style_data::wide_text(style.current_half_icon), IDI_HALF_SHAPE);
  const auto disabled = disabled_.resolve({}, IDI_RELOAD);
  switch (role) {
    case layout_data::IconRole::Ascii:
      return ascii;
    case layout_data::IconRole::Chinese:
      return chinese;
    case layout_data::IconRole::Full:
      return full;
    case layout_data::IconRole::Half:
      return half;
    case layout_data::IconRole::Disabled:
      return disabled;
  }
  return nullptr;
}

class candidate_renderer::paint_pass {
 public:
  paint_pass(candidate_renderer& renderer,
             D2D& device,
             const candidate_frame& frame)
      : renderer_(renderer), device_(device), frame_(frame.model()) {}
  bool draw(bool reversed, int hover_index, float bar_scale);
  ~paint_pass() = default;
  paint_pass(const paint_pass&) = delete;
  paint_pass& operator=(const paint_pass&) = delete;
  paint_pass(paint_pass&&) = delete;
  paint_pass& operator=(paint_pass&&) = delete;

 private:
  void execute(const layout_data::DrawCommand& command,
               layout_data::TextDirection direction);
  void draw_text(const layout_data::DrawCommand& command,
                 layout_data::TextDirection direction);
  // Scoped, non-movable borrow of one frame and its rendering device.
  // NOLINTBEGIN(cppcoreguidelines-avoid-const-or-ref-data-members)
  candidate_renderer& renderer_;
  D2D& device_;
  const layout_data::CandidateFrame& frame_;
  // NOLINTEND(cppcoreguidelines-avoid-const-or-ref-data-members)
};

bool candidate_renderer::draw(D2D& device,
                              const candidate_frame& frame,
                              bool reversed,
                              int hover_index,
                              float bar_scale) {
  paint_pass pass(*this, device, frame);
  return pass.draw(reversed, hover_index, bar_scale);
}

bool candidate_renderer::paint_pass::draw(bool reversed,
                                          int hover_index,
                                          float bar_scale) {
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
  const auto scene =
      layout_data::build_render_scene(frame_, reversed, hover_index, bar_scale);
  for (const auto& command : scene.commands)
    execute(command, scene.direction);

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

namespace {
RECT native_rect(layout_data::Rect rect) {
  return {rect.left, rect.top, rect.right, rect.bottom};
}
corner_rounding native_corners(layout_data::Corners corners) {
  return {corners.top_left, corners.bottom_left, corners.top_right,
          corners.bottom_right, corners.hemispherical};
}
}  // namespace

void candidate_renderer::paint_pass::execute(
    const layout_data::DrawCommand& command,
    layout_data::TextDirection direction) {
  using layout_data::DrawKind;
  const RECT rect = native_rect(command.rect);
  switch (command.kind) {
    case DrawKind::Text:
      draw_text(command, direction);
      break;
    case DrawKind::Shadow:
    case DrawKind::Fill:
      device_.FillGeometry(
          rect, command.color, static_cast<uint32_t>(command.radius),
          native_corners(command.corners), command.kind == DrawKind::Shadow);
      break;
    case DrawKind::Stroke: {
      ComPtr<ID2D1PathGeometry> geometry;
      if (SUCCEEDED(device_.CreateRoundedRectanglePath(
              rect, command.radius, native_corners(command.corners),
              geometry)) &&
          geometry) {
        device_.SetBrushColor(command.color);
        device_.dc->DrawGeometry(geometry.Get(), device_.m_pBrush.Get(),
                                 static_cast<float>(command.stroke_width));
      }
      break;
    }
    case DrawKind::Icon: {
      ComPtr<ID2D1Bitmap1> bitmap;
      const auto icon = renderer_.status_icon(command.icon, frame_.style());
      if (SUCCEEDED(device_.GetCachedBmpFromIcon(icon, bitmap)) && bitmap) {
        device_.dc->DrawBitmap(bitmap.Get(),
                               D2D1::RectF(static_cast<float>(rect.left),
                                           static_cast<float>(rect.top),
                                           static_cast<float>(rect.right),
                                           static_cast<float>(rect.bottom)));
      }
      break;
    }
  }
}

void candidate_renderer::paint_pass::draw_text(
    const layout_data::DrawCommand& command,
    layout_data::TextDirection direction) {
  using layout_data::TextDirection;
  using layout_data::TextRole;
  auto& format = [&]() -> PtTextFormat& {
    switch (command.text_role) {
      case TextRole::Preedit:
        return device_.pPreeditFormat;
      case TextRole::Label:
        return device_.pLabelFormat;
      case TextRole::Comment:
        return device_.pCommentFormat;
      case TextRole::Candidate:
        return device_.pTextFormat;
    }
    return device_.pTextFormat;
  }();
  if (!format.Get() || !device_.m_pWriteFactory)
    return;
  auto text = style_data::wide_text(command.text);
  if (command.text_role == TextRole::Label) {
    const auto label_format =
        style_data::wide_text(frame_.style().label_text_format);
    text = format_candidate_label(text, label_format.c_str());
    if (text.empty())
      return;
  }
  const RECT rect = native_rect(command.rect);
  device_.SetBrushColor(command.color);
  ComPtr<IDWriteTextLayout> text_layout;
  const auto hr = device_.CreateTextLayout(
      text, text.length(), format, static_cast<float>(rect_width(rect)),
      static_cast<float>(rect_height(rect)), text_layout);
  if (FAILED(hr) || !text_layout)
    return;
  const bool vertical = direction == TextDirection::VerticalLtr ||
                        direction == TextDirection::VerticalRtl;
  if (vertical) {
    text_layout->SetReadingDirection(DWRITE_READING_DIRECTION_TOP_TO_BOTTOM);
    text_layout->SetFlowDirection(direction == TextDirection::VerticalLtr
                                      ? DWRITE_FLOW_DIRECTION_LEFT_TO_RIGHT
                                      : DWRITE_FLOW_DIRECTION_RIGHT_TO_LEFT);
  } else {
    text_layout->SetReadingDirection(DWRITE_READING_DIRECTION_LEFT_TO_RIGHT);
    text_layout->SetFlowDirection(DWRITE_FLOW_DIRECTION_TOP_TO_BOTTOM);
  }
  float x = static_cast<float>(rect.left);
  float y = static_cast<float>(rect.top);
  if (direction != TextDirection::Horizontal) {
    DWRITE_OVERHANG_METRICS overhang{};
    text_layout->GetOverhangMetrics(&overhang);
    if (!vertical && overhang.left > 0)
      x += overhang.left;
    if (vertical && overhang.top > 0)
      y += overhang.top;
  }
  device_.DrawTextLayout(text_layout, x, y, command.color);
}

}  // namespace weasel
