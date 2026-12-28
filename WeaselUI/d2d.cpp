#include "d2d.h"
#include "weasel_layout_bridge.h"
#include "weasel_panel_bridge.h"
#include <array>
#include "layout_metrics.h"
#include <Dwmapi.h>
#include <ShellScalingApi.h>
#include <wincodec.h>
#include <winternl.h>
#include <algorithm>
#include <cmath>

import weasel.log;
import weasel.style.snapshot;

#pragma comment(lib, "dxguid.lib")

namespace weasel {
namespace {
// A raw TLS head has no destructor: thread/DLL detach must not release DXGI.
thread_local D2D* deferredD2D = nullptr;

}  // namespace

bool IsLoaderLockHeld() {
  using IsLockedFunc = BOOLEAN(NTAPI*)(PRTL_CRITICAL_SECTION);
  static const auto isLocked = reinterpret_cast<IsLockedFunc>(GetProcAddress(
      GetModuleHandleW(L"ntdll.dll"), "RtlIsCriticalSectionLockedByThread"));
  if (!isLocked)
    return true;
  // PEB::LoaderLock is not exposed by the SDK; these offsets match the
  // Windows x86 and 64-bit (x64/ARM64) PEB layouts checked by DXGI.
#ifdef _WIN64
  constexpr size_t loaderLockOffset = 0x110;
#else
  constexpr size_t loaderLockOffset = 0xa0;
#endif
  const auto peb =
      reinterpret_cast<const BYTE*>(NtCurrentTeb()->ProcessEnvironmentBlock);
  const auto lock =
      *reinterpret_cast<PRTL_CRITICAL_SECTION const*>(peb + loaderLockOffset);
  return !lock || isLocked(lock);
}

namespace {
template <class T>
void project_interface(ComPtr<T>& projection, std::size_t address) {
  // The Rust owner retains its reference. ComPtr acquires its own reference
  // for legacy drawing/measurement calls; no raw ownership is transferred.
  // NOLINTNEXTLINE(cppcoreguidelines-pro-type-reinterpret-cast)
  projection = reinterpret_cast<T*>(address);
}
}  // namespace

DeviceResources& DeviceResources::Get() {
  // Single-threaded D2D factories must not be shared across TSF apartments.
  // Raw TLS deliberately has no destructor under the loader lock. The
  // normal panel lifecycle calls Reset() outside it before thread teardown.
  static thread_local DeviceResources* const instance = new DeviceResources();
  return *instance;
}

DeviceResources::DeviceResources()
    : native_(graphics::new_shared_graphics()), initialized(false) {}

HRESULT DeviceResources::EnsureInitialized() {
  if (IsLoaderLockHeld())
    return E_UNEXPECTED;
  if (initialized)
    return S_OK;
  const auto result = static_cast<HRESULT>(native_->ensure());
  if (FAILED(result))
    return result;
  const auto handles = native_->handles();
  project_interface(direct3dDevice, handles.direct3d);
  project_interface(dxgiDevice, handles.dxgi_device);
  project_interface(dxFactory, handles.dxgi_factory);
  project_interface(d2Factory, handles.d2d_factory);
  project_interface(d2Device, handles.d2d_device);
  project_interface(dcompDevice, handles.composition);
  project_interface(m_pWriteFactory, handles.write_factory);
  project_interface(wicFactory, handles.imaging_factory);
  initialized = true;
  return S_OK;
}

void DeviceResources::Reset() {
  if (IsLoaderLockHeld())
    return;
  SafeReleaseAll(direct3dDevice, dxgiDevice, dxFactory, d2Factory, d2Device,
                 dcompDevice, m_pWriteFactory, wicFactory);
  native_->reset();
  initialized = false;
}

// implementation of D2D::ClearDeviceDependentCaches declared in header
void D2D::ClearDeviceDependentCaches() {
  if (!m_pWriteFactory)
    native_text_->clear_cache();
}

void D2D::ReleaseWindowResources() {
  // detach DC target first
  if (dc)
    dc->SetTarget(nullptr);
  bitmap.Reset();
  surface.Reset();
  visual.Reset();
  target.Reset();
  swapChain.Reset();
  native_window_->clear();
  m_hWnd = nullptr;
}

D2D::D2D(const UIStyle& style)
    : m_style(style),
      m_hWnd(nullptr),
      m_dpiX(96.0f),
      m_dpiY(96.0f),
      native_window_(graphics::new_window_graphics()),
      native_text_(graphics::new_text_graphics()) {
  ReleaseDeferred();
  // Prepare shared device resources early so formats can be built before window
  DeviceResources::Get().EnsureInitialized();
  // initialize dpi scales even without window (defaults to 96 DPI)
  InitDpiInfo();
}

void D2D::DeferRelease(std::shared_ptr<D2D> d2d) {
  if (!d2d)
    return;
  auto* object = d2d.get();
  object->m_nextDeferred = deferredD2D;
  // Keep the existing control block alive without allocating another owner.
  object->m_deferredOwner = std::move(d2d);
  deferredD2D = object;
}

void D2D::ReleaseDeferred() {
  if (IsLoaderLockHeld())
    return;
  // Only drain this thread's objects; the D2D factory is single-threaded.
  while (deferredD2D) {
    auto* object = deferredD2D;
    deferredD2D = object->m_nextDeferred;
    object->m_nextDeferred = nullptr;
    auto owner = std::move(object->m_deferredOwner);
  }
}

void D2D::AttachWindow(HWND hwnd) {
  if (m_hWnd == hwnd && IsReady()) {
    // Keep DPI scale in sync when window stays the same but monitor DPI
    // changes.
    InitDpiInfo();
    return;
  }
  m_hWnd = hwnd;
  InitDpiInfo();
  InitDirect2D();
}

D2D::~D2D() {
  ReleaseWindowResources();
  SafeReleaseAll(direct3dDevice, dxgiDevice, dxFactory, swapChain, d2Factory,
                 d2Device, dc, surface, bitmap, dcompDevice, target, visual,
                 pPreeditFormat, pLabelFormat, pTextFormat, pCommentFormat,
                 m_pWriteFactory, m_pBrush);
  native_text_->clear_cache();
}

void D2D::InitDirect2D() {
  if (IsLoaderLockHeld())
    return;
  const HWND hwnd = m_hWnd;
  ReleaseWindowResources();
  m_hWnd = hwnd;
  dc.Reset();
  m_pBrush.Reset();
  ClearDeviceDependentCaches();

  auto& shared = DeviceResources::Get();
  const auto result = shared.EnsureInitialized();
  if (FAILED(result)) {
    weasel::debug_stream() << "EnsureInitialized failed: "
                           << weasel::hresult_to_string(result);
    return;
  }

  direct3dDevice = shared.direct3dDevice;
  dxgiDevice = shared.dxgiDevice;
  dxFactory = shared.dxFactory;
  d2Factory = shared.d2Factory;
  d2Device = shared.d2Device;
  dcompDevice = shared.dcompDevice;
  m_pWriteFactory = shared.m_pWriteFactory;
  native_text_->set_factory(shared.native_graphics());
  RECT rect{};
  GetClientRect(hwnd, &rect);
  if (rect.right <= rect.left || rect.bottom <= rect.top)
    return;

  // HWND is borrowed only during creation on its owning UI thread.
  // NOLINTNEXTLINE(cppcoreguidelines-pro-type-reinterpret-cast)
  const auto window = reinterpret_cast<std::intptr_t>(hwnd);
  const auto hr = static_cast<HRESULT>(native_window_->rebuild(
      shared.native_graphics(), window,
      static_cast<UINT>(rect.right - rect.left),
      static_cast<UINT>(rect.bottom - rect.top), m_style.antialias_mode));
  if (FAILED(hr)) {
    weasel::debug_stream() << "Create graphics window failed: "
                           << weasel::hresult_to_string(hr);
    return;
  }
  const auto handles = native_window_->handles();
  project_interface(dc, handles.context);
  project_interface(swapChain, handles.swap_chain);
  project_interface(surface, handles.surface);
  project_interface(bitmap, handles.bitmap);
  project_interface(target, handles.target);
  project_interface(visual, handles.visual);
  project_interface(m_pBrush, handles.brush);
}

HRESULT D2D::DeviceStatus() const {
  // The facade keeps its independently owned COM projection live.
  // NOLINTNEXTLINE(cppcoreguidelines-pro-type-reinterpret-cast)
  return static_cast<HRESULT>(graphics::removed_reason(
      reinterpret_cast<std::size_t>(direct3dDevice.Get())));
}
void D2D::ApplyRecovery(graphics::RecoveryStage stage, HRESULT status) {
  if (IsLoaderLockHeld())
    return;
  const auto plan =
      graphics::recovery_plan(stage, status, static_cast<bool>(swapChain));
  if (plan == graphics::RecoveryPlan::ResetShared ||
      plan == graphics::RecoveryPlan::ResetAndRebuild)
    DeviceResources::Get().Reset();
  if (plan == graphics::RecoveryPlan::Rebuild ||
      plan == graphics::RecoveryPlan::ResetAndRebuild)
    InitDirect2D();
}

bool D2D::OnResize(UINT width, UINT height) {
  if (width == 0 || height == 0 || IsLoaderLockHeld())
    return false;
  if (!IsReady()) {
    InitDirect2D();
    return IsReady();
  }
  // Release all external references to the back buffer before Rust resizes.
  dc->SetTarget(nullptr);
  bitmap.Reset();
  surface.Reset();
  const auto hr = static_cast<HRESULT>(native_window_->resize(width, height));
  if (FAILED(hr)) {
    weasel::debug_stream() << "Resize graphics window failed: "
                           << weasel::hresult_to_string(hr);
    ApplyRecovery(graphics::RecoveryStage::Resize, hr);
    return IsReady();
  }
  const auto handles = native_window_->handles();
  project_interface(swapChain, handles.swap_chain);
  project_interface(surface, handles.surface);
  project_interface(bitmap, handles.bitmap);
  return IsReady();
}

namespace {
rust::Slice<const std::uint16_t> utf16_view(const std::wstring& text,
                                            std::size_t count) {
  static_assert(sizeof(wchar_t) == sizeof(std::uint16_t));
  // NOLINTNEXTLINE(cppcoreguidelines-pro-type-reinterpret-cast)
  return {reinterpret_cast<const std::uint16_t*>(text.data()),
          (std::min)(text.size(), count)};
}

}  // namespace

text_line_metrics D2D::GetLineMetrics(const PtTextFormat& format) const {
  if (!format)
    return {0, 0};
  const auto metrics = graphics::line_metrics(
      format->GetFontSize(), m_style.linespacing, m_style.baseline);
  return {metrics.height, metrics.baseline};
}

void D2D::SyncFontFormats() {
  const auto handles = native_text_->active_handles();
  project_interface(pPreeditFormat, handles.preedit);
  project_interface(pTextFormat, handles.candidate);
  project_interface(pLabelFormat, handles.label);
  project_interface(pCommentFormat, handles.comment);
}

void D2D::InitFontFormats() {
  const auto style = style_data::capture_style(m_style);
  native_text_->configure_fonts(style, style,
                                {m_style.label_font_point, m_style.font_point,
                                 m_style.comment_font_point},
                                m_dpiScaleFontPoint);
  SyncFontFormats();
}

void D2D::InitFontFormats(const std::wstring& label_font_face,
                          const int label_font_point,
                          const std::wstring& font_face,
                          const int font_point,
                          const std::wstring& comment_font_face,
                          const int comment_font_point) {
  const auto device_style = style_data::capture_style(m_style);
  auto fonts = style_data::clone_style(device_style);
  fonts.label_font_face = style_data::utf16_text(label_font_face);
  fonts.font_face = style_data::utf16_text(font_face);
  fonts.comment_font_face = style_data::utf16_text(comment_font_face);
  native_text_->configure_fonts(
      fonts, device_style, {label_font_point, font_point, comment_font_point},
      m_dpiScaleFontPoint);
  SyncFontFormats();
}

layout_data::FrameLayout D2D::BuildLayout(
    const layout_data::FrameContent& content,
    const layout_data::FrameStatus& status,
    const style_data::Style& style,
    layout_data::Rect work_area,
    int icon_size) {
  const auto device_style = style_data::capture_style(m_style);
  // The factory projection remains live until the synchronous layout returns.
  // NOLINTNEXTLINE(cppcoreguidelines-pro-type-reinterpret-cast)
  const auto factory = reinterpret_cast<std::size_t>(d2Factory.Get());
  auto geometry = native_text_->build_layout(
      content, status, style, device_style,
      {work_area, factory, m_dpiScaleFontPoint, m_dpiScaleLayout, icon_size});
  SyncFontFormats();
  return geometry;
}

void D2D::InitDirectWriteResources() {
  // dwrite factory is provided by DeviceResources; ensure initialized
  HRESULT hr = DeviceResources::Get().EnsureInitialized();
  if (FAILED(hr))
    return;
  m_pWriteFactory = DeviceResources::Get().m_pWriteFactory;
  native_text_->set_factory(DeviceResources::Get().native_graphics());
  // guard against invalid style
  if (m_style.font_face.empty() || m_style.font_point <= 0)
    return;
  InitFontFormats();
}

bool D2D::BeginDraw() {
  return native_window_->begin_draw();
}
HRESULT D2D::EndDraw() {
  return static_cast<HRESULT>(native_window_->end_draw());
}
HRESULT D2D::Present() {
  return static_cast<HRESULT>(native_window_->present());
}

void D2D::InitDpiInfo() {
  const auto oldDpiScaleFontPoint = m_dpiScaleFontPoint;
  const auto oldDpiScaleLayout = m_dpiScaleLayout;
  // NOLINTNEXTLINE(cppcoreguidelines-pro-type-reinterpret-cast)
  const auto dpi = panel::window_dpi(reinterpret_cast<std::intptr_t>(m_hWnd));
  m_dpiX = dpi.x;
  m_dpiY = dpi.y;
  m_dpiScaleFontPoint = m_dpiY / 72.0f;
  m_dpiScaleLayout = m_dpiY / 96.0;
  if (m_dpiScaleFontPoint != oldDpiScaleFontPoint ||
      m_dpiScaleLayout != oldDpiScaleLayout) {
    native_text_->clear_cache();
    pPreeditFormat.Reset();
    pTextFormat.Reset();
    pLabelFormat.Reset();
    pCommentFormat.Reset();
  }
}

HRESULT D2D::CreateTextLayout(const std::wstring& text,
                              size_t length,
                              const PtTextFormat& format,
                              float width,
                              float height,
                              ComPtr<IDWriteTextLayout>& layout) {
  // A live ComPtr is borrowed during the call. The result carries one owned
  // reference, consumed immediately by Attach; failure returns null.
  // NOLINTNEXTLINE(cppcoreguidelines-pro-type-reinterpret-cast)
  const auto result =
      native_text_->layout(reinterpret_cast<std::size_t>(format.Get()),
                           utf16_view(text, length), width, height);
  // NOLINTNEXTLINE(cppcoreguidelines-pro-type-reinterpret-cast)
  layout.Attach(reinterpret_cast<IDWriteTextLayout*>(result.address));
  return static_cast<HRESULT>(result.hr);
}

void D2D::GetTextSize(const std::wstring& text,
                      size_t count,
                      PtTextFormat& format,
                      LPSIZE size) {
  if (!size)
    return;
  const bool horizontal =
      m_style.layout_type == UIStyle::LAYOUT_HORIZONTAL ||
      m_style.layout_type == UIStyle::LAYOUT_HORIZONTAL_FULLSCREEN;
  const bool vertical =
      m_style.layout_type == UIStyle::LAYOUT_VERTICAL_TEXT ||
      m_style.layout_type == UIStyle::LAYOUT_VERTICAL_TEXT_FULLSCREEN;
  const graphics::TextMeasureSettings settings{
      m_style.max_width,
      m_style.max_height,
      horizontal,
      vertical,
      m_style.vertical_text_left_to_right,
      uses_automatic_line_box(m_style)};
  // NOLINTNEXTLINE(cppcoreguidelines-pro-type-reinterpret-cast)
  const auto result =
      native_text_->measure(reinterpret_cast<std::size_t>(format.Get()),
                            utf16_view(text, count), settings);
  weasel::check_hresult(static_cast<HRESULT>(result.hr));
  *size = {result.width, result.height};
}

int D2D::GetMinimumColumnWidth(PtTextFormat& format) {
  const bool horizontal =
      m_style.layout_type == UIStyle::LAYOUT_HORIZONTAL ||
      m_style.layout_type == UIStyle::LAYOUT_HORIZONTAL_FULLSCREEN;
  const bool vertical =
      m_style.layout_type == UIStyle::LAYOUT_VERTICAL_TEXT ||
      m_style.layout_type == UIStyle::LAYOUT_VERTICAL_TEXT_FULLSCREEN;
  const graphics::TextMeasureSettings settings{
      m_style.max_width,
      m_style.max_height,
      horizontal,
      vertical,
      m_style.vertical_text_left_to_right,
      uses_automatic_line_box(m_style)};
  // NOLINTNEXTLINE(cppcoreguidelines-pro-type-reinterpret-cast)
  return native_text_->column_floor(reinterpret_cast<std::size_t>(format.Get()),
                                    &format == &pCommentFormat, settings);
}

namespace {
layout_data::Rect graphics_rect(const RECT& rect) {
  return {rect.left, rect.top, rect.right, rect.bottom};
}
layout_data::Corners graphics_corners(const corner_rounding& corners) {
  return {corners.top_left, corners.bottom_left, corners.top_right,
          corners.bottom_right, corners.hemispherical};
}
}  // namespace

HRESULT D2D::DrawIcon(HICON icon, const RECT& rect) {
  // NOLINTNEXTLINE(cppcoreguidelines-pro-type-reinterpret-cast)
  return static_cast<HRESULT>(native_window_->draw_icon(
      reinterpret_cast<std::intptr_t>(icon), graphics_rect(rect)));
}

HRESULT D2D::CreateRoundedRectanglePath(const RECT& rect,
                                        float radius,
                                        const corner_rounding& corners,
                                        ComPtr<ID2D1PathGeometry>& geometry) {
  // The factory is borrowed; the returned path transfers one COM reference.
  // NOLINTNEXTLINE(cppcoreguidelines-pro-type-reinterpret-cast)
  const auto result = graphics::create_path(
      reinterpret_cast<std::size_t>(d2Factory.Get()), graphics_rect(rect),
      radius, graphics_corners(corners));
  // NOLINTNEXTLINE(cppcoreguidelines-pro-type-reinterpret-cast)
  geometry.Attach(reinterpret_cast<ID2D1PathGeometry*>(result.address));
  return static_cast<HRESULT>(result.hr);
}

graphics::RemoteFrameState D2D::PrepareRemoteFrame(
    const layout_data::CandidateFrame& frame,
    layout_data::Rect anchor,
    layout_data::Rect work,
    unsigned char mode,
    bool reversed,
    int hover_index,
    float bar_scale,
    int highlighted_override) {
  // NOLINTNEXTLINE(cppcoreguidelines-pro-type-reinterpret-cast)
  return native_window_->prepare_remote_frame(
      frame, {reinterpret_cast<std::intptr_t>(m_hWnd), anchor, work,
              static_cast<std::uint32_t>(m_dpiY), mode, reversed, hover_index,
              bar_scale, highlighted_override});
}

bool D2D::DrawRemoteFrame(const layout_data::CandidateFrame& frame,
                          layout_data::Rect anchor,
                          layout_data::Rect work,
                          unsigned char mode,
                          bool reversed,
                          int hover_index,
                          float bar_scale,
                          int highlighted_override) {
  // NOLINTNEXTLINE(cppcoreguidelines-pro-type-reinterpret-cast)
  return native_window_->remote_frame(
      frame, {reinterpret_cast<std::intptr_t>(m_hWnd), anchor, work,
              static_cast<std::uint32_t>(m_dpiY), mode, reversed, hover_index,
              bar_scale, highlighted_override});
}

graphics::RenderOutcome D2D::DrawFrame(const layout_data::CandidateFrame& frame,
                                       bool reversed,
                                       int hover_index,
                                       float bar_scale,
                                       int highlighted_override) {
  // All four COM format projections remain alive throughout the single
  // synchronous draw call. Rust owns the frame execution and EndDraw scope.
  // NOLINTBEGIN(cppcoreguidelines-pro-type-reinterpret-cast)
  const graphics::RenderInputs inputs{
      reinterpret_cast<std::size_t>(pPreeditFormat.Get()),
      reinterpret_cast<std::size_t>(pTextFormat.Get()),
      reinterpret_cast<std::size_t>(pLabelFormat.Get()),
      reinterpret_cast<std::size_t>(pCommentFormat.Get()),
      static_cast<int>(m_dpiScaleLayout * m_style.shadow_offset_x),
      static_cast<int>(m_dpiScaleLayout * m_style.shadow_offset_y),
      m_dpiScaleLayout * m_style.shadow_radius};
  // NOLINTEND(cppcoreguidelines-pro-type-reinterpret-cast)
  const auto scene = layout_data::build_render_scene_with_highlight(
      frame, reversed, hover_index, bar_scale, highlighted_override);
  return native_window_->draw_scene(*native_text_, scene, frame.style(),
                                    inputs);
}
}  // namespace weasel
