#pragma once
#ifndef D2D_H
#define D2D_H

#include "layout_types.h"
#include "weasel_graphics_bridge.h"
#include <WeaselIPCData.h>
#include <cstdint>
#include <d2d1.h>
#include <d2d1_2.h>
#include <d2d1_2helper.h>
#include <d3d11_2.h>
#include <dcomp.h>
#include <dwrite.h>
#include <dwrite_2.h>
#include <dxgi1_3.h>
#include <memory>
#include <string>
#include <utility>
#include <wrl/client.h>
#include <wincodec.h>

namespace weasel {

using Microsoft::WRL::ComPtr;

bool IsLoaderLockHeld();

typedef ComPtr<IDWriteTextFormat1> PtTextFormat;

template <typename T>
void SafeRelease(ComPtr<T>& t) {
  if (t) {
    t.Reset();
    t = nullptr;
  }
}

template <typename... Ts>
void SafeReleaseAll(Ts&&... args) {
  (SafeRelease(std::forward<Ts>(args)), ...);
}

// Shared device resources for Direct2D/Direct3D/DComposition/DWrite
class DeviceResources {
 public:
  static DeviceResources& Get();

  HRESULT EnsureInitialized();
  // release and reinitialize device resources (used on device lost)
  void Reset();
  const graphics::SharedGraphics& native_graphics() const noexcept {
    return *native_;
  }

  ComPtr<ID3D11Device> direct3dDevice;
  ComPtr<IDXGIDevice> dxgiDevice;
  ComPtr<IDXGIFactory2> dxFactory;
  ComPtr<ID2D1Factory2> d2Factory;
  ComPtr<ID2D1Device1> d2Device;
  ComPtr<IDCompositionDevice> dcompDevice;
  ComPtr<IDWriteFactory2> m_pWriteFactory;
  ComPtr<IWICImagingFactory> wicFactory;

 private:
  DeviceResources();
  rust::Box<graphics::SharedGraphics> native_;
  bool initialized;
};

struct D2D {
  // Construct without window; call AttachWindow when HWND is ready.
  explicit D2D(const ui_style& style);
  // No allocation or cross-thread locking while parking under the loader lock.
  static void DeferRelease(std::shared_ptr<D2D> d2d);
  static void ReleaseDeferred();
  // Allow constructing before window exists; attach window later to finish
  // init.
  void AttachWindow(HWND hwnd);
  bool IsReady() const {
    return dc && swapChain && visual && target && dcompDevice && bitmap &&
           m_pBrush;
  }
  ~D2D();
  void InitDirect2D();
  void InitDirectWriteResources();
  void InitDpiInfo();
  void InitFontFormats();
  void InitFontFormats(const std::wstring& label_font_face,
                       const int label_font_point,
                       const std::wstring& font_face,
                       const int font_point,
                       const std::wstring& comment_font_face,
                       const int comment_font_point);
  layout_data::FrameLayout BuildLayout(const layout_data::FrameContent& content,
                                       const layout_data::FrameStatus& status,
                                       const style_data::Style& style,
                                       layout_data::Rect work_area,
                                       int icon_size);
  HRESULT DeviceStatus() const;
  void ApplyRecovery(graphics::RecoveryStage stage, HRESULT status);
  bool OnResize(UINT width, UINT height);
  bool BeginDraw();
  HRESULT EndDraw();
  HRESULT Present();
  HRESULT CreateTextLayout(const std::wstring& text,
                           size_t length,
                           const PtTextFormat& format,
                           float width,
                           float height,
                           ComPtr<IDWriteTextLayout>& layout);
  void GetTextSize(const std::wstring& text,
                   size_t nCount,
                   PtTextFormat& pTextFormat,
                   LPSIZE lpSize);
  // Measured once per candidate/comment format and width limit.
  [[nodiscard]] int GetMinimumColumnWidth(PtTextFormat& format);
  // Horizontal candidate text uses the style's line box. Ink overhang is
  // deliberately not included in this result.
  text_line_metrics GetLineMetrics(const PtTextFormat& pTextFormat) const;
  HRESULT DrawIcon(HICON icon, const RECT& rect);

  HRESULT CreateRoundedRectanglePath(const RECT& rc,
                                     float radius,
                                     const corner_rounding& roundInfo,
                                     ComPtr<ID2D1PathGeometry>& pPathGeometry);
  graphics::RemoteFrameState PrepareRemoteFrame(
      const layout_data::CandidateFrame& frame,
      layout_data::Rect anchor,
      layout_data::Rect work,
      unsigned char mode,
      bool reversed,
      int hover_index,
      float bar_scale,
      int highlighted_override = -1);
  bool DrawRemoteFrame(const layout_data::CandidateFrame& frame,
                       layout_data::Rect anchor,
                       layout_data::Rect work,
                       unsigned char mode,
                       bool reversed,
                       int hover_index,
                       float bar_scale,
                       int highlighted_override = -1);
  bool RetainsRemoteFrame(unsigned char mode) const {
    return native_window_->remote_retains_frame(mode);
  }
  void ClearRemoteFrame() { native_window_->remote_clear(); }
  void HideRemoteFrame() { native_window_->remote_hide(); }
  graphics::RenderOutcome DrawFrame(const layout_data::CandidateFrame& frame,
                                    bool reversed,
                                    int hover_index,
                                    float bar_scale,
                                    int highlighted_override = -1);
  ComPtr<ID3D11Device> direct3dDevice;
  ComPtr<IDXGIDevice> dxgiDevice;
  ComPtr<IDXGIFactory2> dxFactory;
  ComPtr<IDXGISwapChain1> swapChain;
  ComPtr<ID2D1Factory2> d2Factory;
  ComPtr<ID2D1Device1> d2Device;
  ComPtr<ID2D1DeviceContext> dc;
  ComPtr<IDXGISurface2> surface;
  ComPtr<ID2D1Bitmap1> bitmap;
  ComPtr<IDCompositionDevice> dcompDevice;
  ComPtr<IDCompositionTarget> target;
  ComPtr<IDCompositionVisual> visual;
  PtTextFormat pPreeditFormat;
  PtTextFormat pTextFormat;
  PtTextFormat pLabelFormat;
  PtTextFormat pCommentFormat;
  ComPtr<IDWriteFactory2> m_pWriteFactory;
  ComPtr<ID2D1SolidColorBrush> m_pBrush;
  // clear caches that depend on device/context
  void ClearDeviceDependentCaches();
  // release per-window resources (swapchain/visual/bitmap/dc) without touching
  // shared devices if keepResourcesOnHide is true, ReleaseWindowResources will
  // be a no-op
  void ReleaseWindowResources();
  ui_style m_style;
  HWND m_hWnd;
  float m_dpiX;
  float m_dpiY;
  float m_dpiScaleFontPoint = 96.0f / 72.0f;
  float m_dpiScaleLayout = 1.0f;

 private:
  void SyncFontFormats();
  rust::Box<graphics::WindowGraphics> native_window_;
  rust::Box<graphics::TextGraphics> native_text_;
  D2D* m_nextDeferred = nullptr;
  std::shared_ptr<D2D> m_deferredOwner;
};
}  // namespace weasel
#endif
