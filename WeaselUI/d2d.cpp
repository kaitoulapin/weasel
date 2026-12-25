#include "d2d.h"
#include "weasel_layout_bridge.h"
#include <array>
#include "layout_metrics.h"
#include <Dwmapi.h>
#include <ShellScalingApi.h>
#include <wincodec.h>
#include <winternl.h>
#include <algorithm>
#include <cmath>
#include <regex>
#include <map>

import weasel.log;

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
    if (hr == DXGI_ERROR_DEVICE_RESET || hr == DXGI_ERROR_DEVICE_REMOVED)
      DeviceResources::Get().Reset();
    InitDirect2D();
    return IsReady();
  }
  const auto handles = native_window_->handles();
  project_interface(surface, handles.surface);
  project_interface(bitmap, handles.bitmap);
  return IsReady();
}

std::vector<std::wstring> ws_split(const std::wstring& in,
                                   const std::wstring& delim) {
  std::basic_regex<wchar_t> re{delim};
  return std::vector<std::wstring>{
      std::regex_token_iterator<std::wstring::const_iterator>(in.begin(),
                                                              in.end(), re, -1),
      std::regex_token_iterator<std::wstring::const_iterator>()};
}

static std::wstring MatchWordsOutLowerCaseTrim1st(
    const std::wstring& wstr,
    const std::basic_regex<wchar_t>& pattern) {
  std::wstring mat = L"";
  std::match_results<std::wstring::const_iterator> mc;
  std::wstring::const_iterator iter = wstr.cbegin();
  std::wstring::const_iterator end = wstr.cend();
  while (std::regex_search(iter, end, mc, pattern)) {
    for (const auto& m : mc) {
      mat = m;
      mat = mat.substr(1);
      break;
    }
    iter = mc.suffix().first;
  }
  std::wstring res;
  std::transform(mat.begin(), mat.end(), std::back_inserter(res), ::tolower);
  return res;
}

namespace {
rust::Slice<const std::uint16_t> utf16_view(const std::wstring& text,
                                            std::size_t count) {
  static_assert(sizeof(wchar_t) == sizeof(std::uint16_t));
  // NOLINTNEXTLINE(cppcoreguidelines-pro-type-reinterpret-cast)
  return {reinterpret_cast<const std::uint16_t*>(text.data()),
          (std::min)(text.size(), count)};
}

rust::Vec<graphics::FontMapping> font_mappings(
    const std::vector<std::wstring>& fontVector) {
  rust::Vec<graphics::FontMapping> mappings;
  std::vector<std::wstring> fallbackFontsVector;
  for (UINT32 i = 0; i < fontVector.size(); i++) {
    fallbackFontsVector = ws_split(fontVector[i], L":");
    std::wstring _fontFaceWstr, firstWstr, lastWstr;
    if (fallbackFontsVector.size() == 3) {
      _fontFaceWstr = fallbackFontsVector[0];
      firstWstr = fallbackFontsVector[1];
      lastWstr = fallbackFontsVector[2];
      if (lastWstr.empty())
        lastWstr = L"10ffff";
      if (firstWstr.empty())
        firstWstr = L"0";
    } else if (fallbackFontsVector.size() == 2)  // fontName : codepoint
    {
      _fontFaceWstr = fallbackFontsVector[0];
      firstWstr = fallbackFontsVector[1];
      if (firstWstr.empty())
        firstWstr = L"0";
      lastWstr = L"10ffff";
    } else if (fallbackFontsVector.size() ==
               1)  // if only font defined, use all range
    {
      _fontFaceWstr = fallbackFontsVector[0];
      firstWstr = L"0";
      lastWstr = L"10ffff";
    }
    const auto func = [](std::wstring wstr, UINT fallback) -> UINT {
      try {
        return std::stoul(wstr.c_str(), 0, 16);
      } catch (...) {
        return fallback;
      }
    };
    UINT first = func(firstWstr, 0), last = func(lastWstr, 0x10ffff);
    rust::Vec<std::uint16_t> family;
    family.reserve(_fontFaceWstr.size());
    for (const auto unit : _fontFaceWstr)
      family.push_back(static_cast<std::uint16_t>(unit));
    mappings.push_back({std::move(family), first, last});
  }
  return mappings;
}
}  // namespace

text_line_metrics D2D::GetLineMetrics(const PtTextFormat& format) const {
  if (!format)
    return {0, 0};
  const auto metrics = graphics::line_metrics(
      format->GetFontSize(), m_style.linespacing, m_style.baseline);
  return {metrics.height, metrics.baseline};
}

PtTextFormat D2D::GetOrCreateTextFormat(const std::wstring& face,
                                        int point,
                                        DWRITE_WORD_WRAPPING wrap) {
  if (!m_pWriteFactory || point <= 0 || face.empty())
    return {};
  const bool vertical =
      m_style.layout_type == UIStyle::LAYOUT_VERTICAL_TEXT ||
      m_style.layout_type == UIStyle::LAYOUT_VERTICAL_TEXT_FULLSCREEN;
  const graphics::FontSettings settings{m_dpiScaleFontPoint,
                                        m_style.linespacing,
                                        m_style.baseline,
                                        vertical,
                                        m_style.vertical_text_left_to_right,
                                        uses_automatic_line_box(m_style)};
  auto address = native_text_->cached_format(utf16_view(face, face.size()),
                                             point, wrap, settings);
  if (!address) {
    DWRITE_FONT_WEIGHT weight = DWRITE_FONT_WEIGHT_NORMAL;
    DWRITE_FONT_STYLE style = DWRITE_FONT_STYLE_NORMAL;
    DWRITE_FONT_STRETCH stretch = DWRITE_FONT_STRETCH_NORMAL;
    ParseFontFace(face, weight, style, stretch);
    auto fonts = ws_split(face, L",");
    static const std::basic_regex<wchar_t> styleorweight(
        (L":[^:]*[^a-f0-9:]+[^:]*"), std::basic_regex<wchar_t>::icase);
    if (!fonts.empty())
      fonts.front() = std::regex_replace(fonts.front(), styleorweight, L"");
    graphics::FontDefinition definition{weight, style, stretch,
                                        font_mappings(fonts)};
    address = native_text_->create_format(utf16_view(face, face.size()), point,
                                          wrap, settings, definition);
  }
  PtTextFormat format;
  project_interface(format, address);
  return format;
}

void D2D::InitFontFormats() {
  InitFontFormats(m_style.label_font_face, m_style.label_font_point,
                  m_style.font_face, m_style.font_point,
                  m_style.comment_font_face, m_style.comment_font_point);
}

void D2D::InitFontFormats(const std::wstring& label_font_face,
                          const int label_font_point,
                          const std::wstring& font_face,
                          const int font_point,
                          const std::wstring& comment_font_face,
                          const int comment_font_point) {
  bool vertical_text_layout =
      (m_style.layout_type == UIStyle::LAYOUT_VERTICAL_TEXT ||
       m_style.layout_type == UIStyle::LAYOUT_VERTICAL_TEXT_FULLSCREEN);
  DWRITE_WORD_WRAPPING wrapping =
      ((m_style.max_width == 0 && !vertical_text_layout) ||
       (m_style.max_height == 0 && vertical_text_layout))
          ? DWRITE_WORD_WRAPPING_NO_WRAP
          : DWRITE_WORD_WRAPPING_WHOLE_WORD;
  DWRITE_WORD_WRAPPING wrapping_preedit =
      ((m_style.max_width == 0 && !vertical_text_layout) ||
       (m_style.max_height == 0 && vertical_text_layout))
          ? DWRITE_WORD_WRAPPING_NO_WRAP
          : DWRITE_WORD_WRAPPING_CHARACTER;
  pPreeditFormat =
      GetOrCreateTextFormat(font_face, font_point, wrapping_preedit);
  pTextFormat = GetOrCreateTextFormat(font_face, font_point, wrapping);
  pLabelFormat =
      GetOrCreateTextFormat(label_font_face, label_font_point, wrapping);
  pCommentFormat =
      GetOrCreateTextFormat(comment_font_face, comment_font_point, wrapping);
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
  if (m_hWnd) {
    const UINT dpi = GetDpiForWindow(m_hWnd);
    if (dpi > 0) {
      m_dpiX = static_cast<float>(dpi);
      m_dpiY = static_cast<float>(dpi);
    } else {
      HMONITOR const mon = MonitorFromWindow(m_hWnd, MONITOR_DEFAULTTONEAREST);
      UINT x = 0, y = 0;
      weasel::check_hresult(GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &x, &y));
      m_dpiX = static_cast<float>(x);
      m_dpiY = static_cast<float>(y);
      if (m_dpiY == 0)
        m_dpiX = m_dpiY = 96.0f;
    }
  } else {
    m_dpiY = m_dpiX = 96.0f;
  }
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

void D2D::ParseFontFace(const std::wstring& fontFaceStr,
                        DWRITE_FONT_WEIGHT& fontWeight,
                        DWRITE_FONT_STYLE& fontStyle,
                        DWRITE_FONT_STRETCH& fontStretch) {
  static const std::basic_regex<wchar_t> patWeight(
      L"(:thin|:extra_light|:ultra_light|:light|:semi_light|:medium|:demi_bold|"
      L":semi_bold|:bold|:extra_bold|:ultra_bold|:black|:heavy|:extra_black|:"
      L"ultra_black)",
      std::basic_regex<wchar_t>::icase);
  static const std::map<std::wstring, DWRITE_FONT_WEIGHT> _mapWeight = {
      {L"thin", DWRITE_FONT_WEIGHT_THIN},
      {L"extra_light", DWRITE_FONT_WEIGHT_EXTRA_LIGHT},
      {L"ultra_light", DWRITE_FONT_WEIGHT_ULTRA_LIGHT},
      {L"light", DWRITE_FONT_WEIGHT_LIGHT},
      {L"semi_light", DWRITE_FONT_WEIGHT_SEMI_LIGHT},
      {L"medium", DWRITE_FONT_WEIGHT_MEDIUM},
      {L"demi_bold", DWRITE_FONT_WEIGHT_DEMI_BOLD},
      {L"semi_bold", DWRITE_FONT_WEIGHT_SEMI_BOLD},
      {L"bold", DWRITE_FONT_WEIGHT_BOLD},
      {L"extra_bold", DWRITE_FONT_WEIGHT_EXTRA_BOLD},
      {L"ultra_bold", DWRITE_FONT_WEIGHT_ULTRA_BOLD},
      {L"black", DWRITE_FONT_WEIGHT_BLACK},
      {L"heavy", DWRITE_FONT_WEIGHT_HEAVY},
      {L"extra_black", DWRITE_FONT_WEIGHT_EXTRA_BLACK},
      {L"normal", DWRITE_FONT_WEIGHT_NORMAL},
      {L"ultra_black", DWRITE_FONT_WEIGHT_ULTRA_BLACK}};
  const std::wstring weight =
      MatchWordsOutLowerCaseTrim1st(fontFaceStr, patWeight);
  const auto it = _mapWeight.find(weight);
  fontWeight =
      (it != _mapWeight.end()) ? it->second : DWRITE_FONT_WEIGHT_NORMAL;

  static const std::basic_regex<wchar_t> patStyle(
      L"(:italic|:oblique|:normal)", std::basic_regex<wchar_t>::icase);
  static const std::map<std::wstring, DWRITE_FONT_STYLE> _mapStyle = {
      {L"italic", DWRITE_FONT_STYLE_ITALIC},
      {L"oblique", DWRITE_FONT_STYLE_OBLIQUE},
      {L"normal", DWRITE_FONT_STYLE_NORMAL},
  };
  const std::wstring style =
      MatchWordsOutLowerCaseTrim1st(fontFaceStr, patStyle);
  const auto it2 = _mapStyle.find(style);
  fontStyle = (it2 != _mapStyle.end()) ? it2->second : DWRITE_FONT_STYLE_NORMAL;

  static const std::basic_regex<wchar_t> patStretch(
      L"(:undefined|:ultra_condensed|:extra_condensed|"
      L":condensed|:semi_condensed|"
      L":normal_stretch|:medium_stretch|:semi_expanded|"
      L":expanded|:extra_expanded|:ultra_expanded)",
      std::basic_regex<wchar_t>::icase);
  const std::map<std::wstring, DWRITE_FONT_STRETCH> _mapStretch = {
      {L"undefined", DWRITE_FONT_STRETCH_UNDEFINED},
      {L"ultra_condensed", DWRITE_FONT_STRETCH_ULTRA_CONDENSED},
      {L"extra_condensed", DWRITE_FONT_STRETCH_EXTRA_CONDENSED},
      {L"condensed", DWRITE_FONT_STRETCH_CONDENSED},
      {L"semi_condensed", DWRITE_FONT_STRETCH_SEMI_CONDENSED},
      {L"normal_stretch", DWRITE_FONT_STRETCH_NORMAL},
      {L"medium_stretch", DWRITE_FONT_STRETCH_MEDIUM},
      {L"semi_expanded", DWRITE_FONT_STRETCH_SEMI_EXPANDED},
      {L"expanded", DWRITE_FONT_STRETCH_EXPANDED},
      {L"extra_expanded", DWRITE_FONT_STRETCH_EXTRA_EXPANDED},
      {L"ultra_expanded", DWRITE_FONT_STRETCH_ULTRA_EXPANDED}};
  const std::wstring stretch =
      MatchWordsOutLowerCaseTrim1st(fontFaceStr, patStretch);
  const auto it3 = _mapStretch.find(stretch);
  fontStretch =
      (it3 != _mapStretch.end()) ? it3->second : DWRITE_FONT_STRETCH_NORMAL;
  if (fontStretch == DWRITE_FONT_STRETCH_UNDEFINED)
    fontStretch = DWRITE_FONT_STRETCH_NORMAL;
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
  if (!format || !m_pWriteFactory)
    return 0;

  auto& cache = &format == &pCommentFormat ? comment_column_width_
                                           : candidate_column_width_;
  if (cache.format.Get() == format.Get() &&
      cache.max_width == m_style.max_width)
    return cache.width;

  // Probe single-scalar representative glyphs with the actual selected
  // font fallback and DPI. Complex or missing-font sequences do not set
  // the baseline; their actual measured width can enlarge the column.
  constexpr std::array samples{L"\u4e2d",     L"\u3042",     L"\ud55c",
                               L"\uff37",     L"\U0001f4d6", L"\U0001f4da",
                               L"\U0001f600", L"\U0001f680"};
  int width = 0;
  for (const std::wstring_view sample : samples) {
    const std::wstring text(sample);
    SIZE size{};
    GetTextSize(text, text.size(), format, &size);
    width = (std::max)(width, static_cast<int>(size.cx));
  }
  if (m_style.max_width > 0)
    width = (std::min)(width, m_style.max_width);
  cache = {format, m_style.max_width, width};
  return width;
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

HRESULT D2D::FillGeometry(const RECT& rect,
                          uint32_t color,
                          uint32_t radius,
                          corner_rounding corners,
                          bool shadow) {
  const graphics::FillSettings settings{
      radius, shadow,
      static_cast<int>(m_dpiScaleLayout * m_style.shadow_offset_x),
      static_cast<int>(m_dpiScaleLayout * m_style.shadow_offset_y),
      m_dpiScaleLayout * m_style.shadow_radius};
  return static_cast<HRESULT>(native_window_->fill_geometry(
      graphics_rect(rect), color, graphics_corners(corners), settings));
}

HRESULT D2D::DrawStroke(const RECT& rect,
                        uint32_t color,
                        float radius,
                        const corner_rounding& corners,
                        float width) {
  return static_cast<HRESULT>(native_window_->stroke_geometry(
      graphics_rect(rect), color, radius, graphics_corners(corners), width));
}

HRESULT D2D::DrawCandidateText(const RECT& rect,
                               const std::wstring& text,
                               const PtTextFormat& format,
                               layout_data::TextDirection direction,
                               uint32_t color) {
  // The font remains owned by the caller for this synchronous draw.
  // NOLINTNEXTLINE(cppcoreguidelines-pro-type-reinterpret-cast)
  return static_cast<HRESULT>(native_window_->draw_text(
      *native_text_, reinterpret_cast<std::size_t>(format.Get()),
      utf16_view(text, text.size()), graphics_rect(rect), direction, color));
}
}  // namespace weasel
