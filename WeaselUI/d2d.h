#pragma once
#ifndef D2D_H
#define D2D_H

#include "layout_types.h"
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
#include <map>
#include <memory>
#include <mutex>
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
  bool initialized;
};

struct D2D {
  // Construct without window; call AttachWindow when HWND is ready.
  explicit D2D(const UIStyle& style);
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
  PtTextFormat GetOrCreateTextFormat(const std::wstring& face,
                                     int point,
                                     DWRITE_WORD_WRAPPING wrap);
  void InitFontFormats(const std::wstring& label_font_face,
                       const int label_font_point,
                       const std::wstring& font_face,
                       const int font_point,
                       const std::wstring& comment_font_face,
                       const int comment_font_point);
  bool OnResize(UINT width, UINT height);
  void SetBrushColor(uint32_t color);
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
  void GetStableTextSize(const std::wstring& text,
                         size_t nCount,
                         PtTextFormat& pTextFormat,
                         LPSIZE lpSize);
  text_line_metrics GetLineMetrics(const PtTextFormat& pTextFormat) const;
  void SetFontFallback(PtTextFormat textFormat,
                       const std::vector<std::wstring>& fontVector);
  void ParseFontFace(const std::wstring& fontFaceStr,
                     DWRITE_FONT_WEIGHT& fontWeight,
                     DWRITE_FONT_STYLE& fontStyle,
                     DWRITE_FONT_STRETCH& fontStretch);
  HRESULT GetBmpFromIcon(HICON hIcon, ComPtr<ID2D1Bitmap1>& pBitmap);
  HRESULT GetCachedBmpFromIcon(HICON hIcon, ComPtr<ID2D1Bitmap1>& pBitmap);

  HRESULT CreateRoundedRectanglePath(const RECT& rc,
                                     float radius,
                                     const corner_rounding& roundInfo,
                                     ComPtr<ID2D1PathGeometry>& pPathGeometry);
  HRESULT FillGeometry(const RECT& rect,
                       uint32_t color,
                       uint32_t radius,
                       corner_rounding roundInfo,
                       bool to_blur = false);
  HRESULT DrawTextLayout(ComPtr<IDWriteTextLayout> pTextLayout,
                         float x,
                         float y,
                         uint32_t color);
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
  HICON cachedIcon = nullptr;
  ComPtr<ID2D1Bitmap1> cachedIconBitmap;
  struct CachedTextFormat {
    PtTextFormat format;
    uint64_t last_used;
  };

  static constexpr size_t kMaxTextFormatCacheEntries = 32;
  std::map<std::wstring, CachedTextFormat> textFormatCache;
  uint64_t textFormatCacheClock = 0;
  std::mutex cacheMutex;
  // clear caches that depend on device/context
  void ClearDeviceDependentCaches();
  // release per-window resources (swapchain/visual/bitmap/dc) without touching
  // shared devices if keepResourcesOnHide is true, ReleaseWindowResources will
  // be a no-op
  void ReleaseWindowResources();
  UIStyle m_style;
  HWND m_hWnd;
  float m_dpiX;
  float m_dpiY;
  float m_dpiScaleFontPoint = 96.0f / 72.0f;
  float m_dpiScaleLayout = 1.0f;

 private:
  struct column_width_cache {
    PtTextFormat format;
    int max_width{};
    int width{};
  };
  column_width_cache candidate_column_width_;
  column_width_cache comment_column_width_;
  D2D* m_nextDeferred = nullptr;
  std::shared_ptr<D2D> m_deferredOwner;
};
}  // namespace weasel
#endif
