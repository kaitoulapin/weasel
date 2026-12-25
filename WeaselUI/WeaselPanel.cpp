#include "WeaselPanel.h"
#include "d2d_layout_metrics.h"
#include <cassert>
#include <memory>
#include <utility>
#include <mutex>
#include <windowsx.h>
#include <wrl/client.h>
#include <wil/resource.h>

import weasel.log;
import weasel.geometry;

using namespace weasel;

#define DPI_SCALE(t) (int)(t * m_pD2D->m_dpiScaleLayout)
#define COLORTRANSPARENT(color) ((color & 0xff000000) == 0)
#define COLORNOTTRANSPARENT(color) ((color & 0xff000000) != 0)

namespace {
constexpr UINT WM_WEASEL_REFRESH = WM_APP + 1;

// The same static UI archive is linked into the server, Settings and TSF.
// Register the class against the module containing the WndProc, not the host
// executable. Keep a lease for every panel so another STA cannot unregister
// the class between registration and CreateWindowEx.
constexpr wchar_t kPanelClass[] = L"WeaselPanel";
std::mutex panelClassMutex;
size_t panelClassUsers = 0;

HINSTANCE AcquirePanelClass(WNDPROC windowProc) {
  HINSTANCE instance = nullptr;
  if (!GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS |
                              GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                          reinterpret_cast<LPCWSTR>(windowProc), &instance))
    return nullptr;
  std::lock_guard lock(panelClassMutex);
  if (!panelClassUsers) {
    WNDCLASSW cls{};
    cls.lpfnWndProc = windowProc;
    cls.hInstance = instance;
    cls.hCursor = LoadCursorW(nullptr, IDC_ARROW);
    cls.lpszClassName = kPanelClass;
    if (!RegisterClassW(&cls)) {
      WNDCLASSW existing{};
      if (GetLastError() != ERROR_CLASS_ALREADY_EXISTS ||
          !GetClassInfoW(instance, kPanelClass, &existing) ||
          existing.lpfnWndProc != windowProc)
        return nullptr;
    }
  }
  ++panelClassUsers;
  return instance;
}

void ReleasePanelClass(HINSTANCE instance) {
  if (!instance)
    return;
  std::lock_guard lock(panelClassMutex);
  assert(panelClassUsers > 0);
  if (--panelClassUsers == 0)
    UnregisterClassW(kPanelClass, instance);
}

class ThreadDpiAwarenessScope {
 public:
  ThreadDpiAwarenessScope() {
    using SetThreadDpiAwarenessContextFunc =
        DPI_AWARENESS_CONTEXT(WINAPI*)(DPI_AWARENESS_CONTEXT);
    const auto pSetThreadDpiAwarenessContext =
        reinterpret_cast<SetThreadDpiAwarenessContextFunc>(GetProcAddress(
            GetModuleHandleW(L"user32.dll"), "SetThreadDpiAwarenessContext"));
    if (pSetThreadDpiAwarenessContext) {
      old_context_ = pSetThreadDpiAwarenessContext(
          DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
      setter_ = pSetThreadDpiAwarenessContext;
    }
  }

  ~ThreadDpiAwarenessScope() {
    if (setter_) {
      setter_(old_context_);
    }
  }

 private:
  DPI_AWARENESS_CONTEXT old_context_ = nullptr;
  DPI_AWARENESS_CONTEXT(WINAPI* setter_)(DPI_AWARENESS_CONTEXT) = nullptr;
};

}  // namespace

WeaselPanel::WeaselPanel(std::shared_ptr<ui_model> model)
    : model_(std::move(model)),
      m_ctx(model_->context),
      m_status(model_->status),
      m_in_server(model_->in_server),
      m_style(model_->style),
      m_ostyle(model_->previous_style),
      m_uiCallback(model_->callback),
      m_hWnd(nullptr) {
  // Prepare shared graphics resources early to reduce first paint latency.
  m_pD2D = std::make_shared<D2D>(m_style);
}

WeaselPanel::~WeaselPanel() {
  if (IsWindow())
    DestroyWindow();
  ReleaseAllResources();
  ReleasePanelClass(m_windowClassInstance);
}

BOOL WeaselPanel::IsWindow() const {
  return ::IsWindow(m_hWnd);
}

HWND WeaselPanel::hwnd() const {
  return m_hWnd;
}

void WeaselPanel::_ClearTimers() {
  if (!m_hWnd)
    return;
  if (m_clickTimer) {
    ::KillTimer(m_hWnd, AUTOREV_TIMER);
    m_clickTimer = 0;
  }
  if (m_autoHideTimer) {
    ::KillTimer(m_hWnd, AUTOHIDE_TIMER);
    m_autoHideTimer = 0;
  }
}

void WeaselPanel::ShowWithTimeout(size_t millisec) {
  if (!m_hWnd)
    return;
  ShowWindow(SW_SHOWNA);
  // cancel existing auto-hide timer if any
  if (m_autoHideTimer) {
    ::KillTimer(m_hWnd, m_autoHideTimer);
    m_autoHideTimer = 0;
  }
  m_autoHideTimer =
      ::SetTimer(m_hWnd, AUTOHIDE_TIMER, static_cast<UINT>(millisec), NULL);
}

bool WeaselPanel::IsCountingDown() const {
  return m_autoHideTimer != 0;
}

void WeaselPanel::ShowWindow(int nCmdShow) {
  if (IsLoaderLockHeld())
    return;
  if (nCmdShow == SW_HIDE) {
    pressed_frame_.reset();
    pressed_index_ = -1;
    if (m_clickTimer) {
      KillTimer(m_hWnd, AUTOREV_TIMER);
      m_clickTimer = 0;
    }
    m_bar_scale = 1.0f;
  }
  ::ShowWindow(m_hWnd, nCmdShow);
  if (m_pD2D) {
    if (nCmdShow != SW_HIDE) {
      // ensure window resources exist when showing
      if (!m_pD2D->swapChain) {
        m_pD2D->AttachWindow(m_hWnd);
        if (!m_style.font_face.empty())
          m_pD2D->InitDirectWriteResources();
      }
    }
  }
}

void WeaselPanel::DestroyWindow() {
  if (destroying_)
    return;
  destroying_ = true;
  const auto finish = wil::scope_exit([&] { destroying_ = false; });
  // clear timers before releasing window resources
  _ClearTimers();

  if (painting_) {
    release_window_pending_ = true;
  } else if (m_pD2D) {
    if (IsLoaderLockHeld()) {
      D2D::DeferRelease(std::move(m_pD2D));
    } else {
      m_pD2D->ReleaseWindowResources();
    }
  }
  ::DestroyWindow(m_hWnd);
  m_hWnd = nullptr;
}

void WeaselPanel::ReleaseAllResources() {
  // ensure timers are killed before releasing window/device resources
  _ClearTimers();
  if (painting_) {
    release_all_pending_ = true;
    return;
  }

  if (m_pD2D) {
    if (IsLoaderLockHeld()) {
      D2D::DeferRelease(std::move(m_pD2D));
      return;
    }
    m_pD2D->ReleaseWindowResources();
    // explicitly reset shared devices
    DeviceResources::Get().Reset();
    m_pD2D.reset();
  }
  D2D::ReleaseDeferred();
}

void WeaselPanel::MoveTo(RECT rc) {
  if (!m_hWnd || !m_frame || !m_pD2D || IsLoaderLockHeld())
    return;
  m_redraw_by_monitor_change = false;
  bool should_reset_sticky =
      (m_frame->context.empty() || (abs(rc.left - m_inputPos.left) > 50) ||
       (abs(rc.top - m_inputPos.top) > 50));
  if (should_reset_sticky && m_sticky) {
    m_sticky = false;
    m_inputPos = rc;
    m_inputPos.bottom += 6;
    _Reposition(true);
    RedrawWindow();
    return;
  }
  if (m_frame->style.ascii_tip_follow_cursor && m_frame->context.empty() &&
      (!m_frame->status.composing) && m_frame->layout.show_status_icon) {
    POINT p;
    ::GetCursorPos(&p);
    const int icon_size = GetSystemMetrics(SM_CXICON);
    RECT irc{p.x - icon_size, p.y - icon_size, p.x, p.y};
    m_inputPos = irc;
    _Reposition(true);
    RedrawWindow();
  } else if (!(rc.left == m_inputPos.left && rc.bottom != m_inputPos.bottom &&
               abs(rc.bottom - m_inputPos.bottom) < 6) ||
             m_frame->layout.show_status_icon) {
    m_inputPos = rc;
    m_inputPos.bottom += 6;
    bool m_istorepos_buf = m_istorepos;
    _Reposition(true);
    if (m_redraw_by_monitor_change) {
      Refresh();
      return;
    }
    if (m_frame &&
        (m_istorepos != m_istorepos_buf || !m_frame->context.aux.empty() ||
         m_frame->layout.show_status_icon)) {
      RedrawWindow();
    }
  }
}

bool WeaselPanel::_ResizeWindow() {
  // SetWindowPos can re-enter Refresh() and replace the owning layout.
  const SIZE size = m_frame->layout.size;
  const auto generation = m_layoutGeneration;
  const HWND hwnd = m_hWnd;
  // Reject invalid signed dimensions before OnResize converts them to UINT.
  if (size.cx <= 0 || size.cy <= 0) {
    weasel::debug_stream() << "Skipping invalid candidate window size: "
                           << size.cx << "x" << size.cy;
    return false;
  }
  RECT client_rect{};
  GetClientRect(m_hWnd, &client_rect);
  const int client_width = client_rect.right - client_rect.left;
  const int client_height = client_rect.bottom - client_rect.top;
  if (m_lastWindowWidth == size.cx && m_lastWindowHeight == size.cy &&
      client_width == size.cx && client_height == size.cy &&
      m_pD2D->IsReady()) {
    return true;
  }
  if (!SetWindowPos(hwnd, 0, 0, 0, size.cx, size.cy,
                    SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOZORDER | SWP_NOREDRAW))
    return false;
  if (!m_hWnd || m_hWnd != hwnd || !m_pD2D)
    return false;
  if (generation != m_layoutGeneration) {
    // The outer SetWindowPos may have overwritten the nested refresh's size.
    if (!m_refreshPending)
      m_refreshPending = !!PostMessage(hwnd, WM_WEASEL_REFRESH, 0, 0);
    return false;
  }
  if (!m_pD2D->OnResize(size.cx, size.cy))
    return false;
  m_lastWindowWidth = size.cx;
  m_lastWindowHeight = size.cy;
  return true;
}

bool WeaselPanel::NeedsRefresh() const {
  return !m_frame || m_frame->context != m_ctx ||
         !(m_frame->status == m_status) || m_frame->style != m_style;
}

void WeaselPanel::Refresh() {
  if (!m_hWnd || destroying_ || IsLoaderLockHeld())
    return;
  if (painting_) {
    if (!m_refreshPending)
      m_refreshPending = !!PostMessage(m_hWnd, WM_WEASEL_REFRESH, 0, 0);
    return;
  }
  if (!m_pD2D)
    m_pD2D = std::make_shared<D2D>(m_style);
  if (m_pD2D->m_style != m_style)
    m_pD2D->m_style = m_style;
  m_pD2D->AttachWindow(m_hWnd);
  if (!m_style.font_face.empty() &&
      (m_ostyle != m_style || !m_pD2D->pTextFormat))
    m_pD2D->InitDirectWriteResources();
  m_ostyle = m_style;
  auto hr = m_pD2D->direct3dDevice
                ? m_pD2D->direct3dDevice->GetDeviceRemovedReason()
                : DXGI_ERROR_DEVICE_REMOVED;
  if (hr != S_OK) {
    weasel::debug_stream() << "Device removed detected: "
                           << weasel::hresult_to_string(hr);
    DeviceResources::Get().Reset();
    if (m_pD2D->swapChain)  // only reinit window resources if attached
      m_pD2D->InitDirect2D();
  }
  d2d_layout_metrics metrics(*m_pD2D);
  const RECT area = is_fullscreen_layout(m_style.layout_type)
                        ? monitor_work_area(m_inputPos)
                        : RECT{};
  auto next = build_candidate_frame(m_ctx, m_status, m_style, m_in_server, area,
                                    metrics, ++m_layoutGeneration);
  if (!next) {
    m_frame.reset();
    return;
  }
  if (m_frame && m_frame->count() > 0 && next->count() == 0)
    m_sticky = false;
  m_frame = std::make_shared<const candidate_frame>(std::move(*next));
  if (pressed_frame_ && !same_candidate_page(*pressed_frame_, *m_frame)) {
    pressed_frame_.reset();
    pressed_index_ = -1;
    if (m_clickTimer) {
      KillTimer(m_hWnd, AUTOREV_TIMER);
      m_clickTimer = 0;
    }
    m_bar_scale = 1.0f;
  }
  if (!_ResizeWindow())
    return;
  if (m_preview_mode) {
    if (!m_preview_positioned && !m_preview_detached)
      RepositionPreview();
  } else {
    _Reposition();
  }
  RedrawWindow();
}

void WeaselPanel::RepositionPreview() {
  if (!m_hWnd || !m_preview_mode || m_preview_detached || !m_parent || !m_frame)
    return;
  RECT parent_rect{};
  if (!GetWindowRect(m_parent, &parent_rect))
    return;
  const int width = m_frame->layout.size.cx;
  const int height = m_frame->layout.size.cy;
  int x = parent_rect.left + (parent_rect.right - parent_rect.left - width) / 2;
  int y = parent_rect.top - height;
  MONITORINFO monitor{sizeof(monitor)};
  if (GetMonitorInfo(MonitorFromWindow(m_parent, MONITOR_DEFAULTTONEAREST),
                     &monitor)) {
    const RECT& work = monitor.rcWork;
    if (y < work.top)
      y = parent_rect.bottom;
    x = std::clamp(x, static_cast<int>(work.left),
                   (std::max)(static_cast<int>(work.left),
                              static_cast<int>(work.right) - width));
    y = std::clamp(y, static_cast<int>(work.top),
                   (std::max)(static_cast<int>(work.top),
                              static_cast<int>(work.bottom) - height));
  }
  SetWindowPos(m_hWnd, HWND_TOP, x, y, 0, 0,
               SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER);
  m_preview_positioned = true;
}

BOOL WeaselPanel::Create(HWND parent, bool preview_mode) {
  if (IsLoaderLockHeld() || painting_ || destroying_)
    return FALSE;
  D2D::ReleaseDeferred();
  if (m_hWnd)
    return !!m_hWnd;
  m_parent = parent;
  m_preview_mode = preview_mode;
  m_preview_positioned = false;
  m_preview_detached = false;
  m_hoverIndex = -1;
  POINT cursor_pos = {0, 0};
  if (::GetCursorPos(&cursor_pos)) {
    m_lastCursorPos = POINT(cursor_pos.x, cursor_pos.y);
  } else {
    m_lastCursorPos = POINT(-1, -1);
  }
  if (!m_windowClassInstance)
    m_windowClassInstance = AcquirePanelClass(WindowProc);
  if (!m_windowClassInstance)
    return FALSE;
  ThreadDpiAwarenessScope dpi_scope;
  const DWORD ex_style = WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE |
                         (m_preview_mode ? 0 : WS_EX_TOPMOST) |
                         WS_EX_NOREDIRECTIONBITMAP;
  m_hWnd =
      CreateWindowEx(ex_style, kPanelClass, kPanelClass,
                     WS_POPUP | WS_CLIPSIBLINGS, CW_USEDEFAULT, CW_USEDEFAULT,
                     10, 10, parent, nullptr, m_windowClassInstance, this);
  if (m_hWnd) {
    if (!m_pD2D) {
      weasel::debug_stream() << "m_style.font_face: " << m_style.font_face;
      m_pD2D = std::make_shared<D2D>(m_style);
    }
    m_pD2D->m_style = m_style;
    m_pD2D->AttachWindow(m_hWnd);
    if (!m_style.font_face.empty())
      m_pD2D->InitDirectWriteResources();
    m_ostyle = m_style;
  }
  return !!m_hWnd;
}

void WeaselPanel::DoPaint() {
  // Retain the published frame even if a nested Windows message replaces it.
  const auto frame = m_frame;
  const auto device = m_pD2D;
  if (!frame || !device || painting_ || destroying_ || IsLoaderLockHeld())
    return;
  painting_ = true;
  const auto finish = wil::scope_exit([&] {
    painting_ = false;
    const bool release_all = std::exchange(release_all_pending_, false);
    const bool release_window = std::exchange(release_window_pending_, false);
    if (release_all)
      ReleaseAllResources();
    else if (release_window && m_pD2D && !m_hWnd)
      m_pD2D->ReleaseWindowResources();
  });
  const auto window = m_hWnd;
  const bool reversed = m_istorepos;
  if (m_renderer.draw(*device, *frame, reversed, m_hoverIndex, m_bar_scale) &&
      window && m_hWnd == window) {
    presented_frame_ = frame;
    presented_reversed_ = reversed;
  }
}

std::shared_ptr<const candidate_frame> WeaselPanel::interactive_frame() const {
  const auto frame = m_frame;
  if (destroying_ || !frame || !presented_frame_ || frame->hidden ||
      m_istorepos != presented_reversed_)
    return {};
  if (frame != presented_frame_ &&
      !same_hit_geometry(*presented_frame_, *frame))
    return {};
  return frame;
}

bool WeaselPanel::dispatch_event(candidate_event event) {
  const auto frame = m_frame;
  // The receiver may synchronously update or destroy the window. Keep the
  // callback itself alive through dispatch; never use borrowed event fields.
  if (!m_hWnd || !frame || !accepts_event(*frame, event) || !m_uiCallback)
    return false;
  const auto callback = m_uiCallback;
  auto index = event.index;
  switch (event.action) {
    case candidate_action::none:
      return false;
    case candidate_action::select:
      callback(&index, nullptr, nullptr, nullptr);
      break;
    case candidate_action::highlight:
      callback(nullptr, &index, nullptr, nullptr);
      break;
    case candidate_action::previous_page:
    case candidate_action::next_page: {
      bool next = event.action == candidate_action::next_page;
      callback(nullptr, nullptr, &next, nullptr);
      break;
    }
    case candidate_action::scroll_up:
    case candidate_action::scroll_down: {
      bool down = event.action == candidate_action::scroll_down;
      callback(nullptr, nullptr, nullptr, &down);
      break;
    }
  }
  return true;
}

void WeaselPanel::_Reposition(bool adj) {
  if (!m_frame || !m_hWnd || !m_pD2D || IsLoaderLockHeld())
    return;
  RECT rcWorkArea;
  memset(&rcWorkArea, 0, sizeof(rcWorkArea));
  HMONITOR hMonitor = MonitorFromRect(&m_inputPos, MONITOR_DEFAULTTONEAREST);
  if (hMonitor) {
    MONITORINFO info;
    info.cbSize = sizeof(MONITORINFO);
    if (GetMonitorInfo(hMonitor, &info)) {
      rcWorkArea = info.rcWork;
    }
    if (hMonitor != m_hMonitor) {
      m_hMonitor = hMonitor;
      m_redraw_by_monitor_change = true;
    }
  }
  RECT rcWindow{};
  GetWindowRect(m_hWnd, &rcWindow);
  int width = rect_width(rcWindow);
  int height = rect_height(rcWindow);
  rcWorkArea.right -= width;
  rcWorkArea.bottom -= height;
  int x = m_inputPos.left;
  int y = m_inputPos.bottom;
  if (DPI_SCALE(m_frame->style.shadow_radius)) {
    x -= (DPI_SCALE(m_frame->style.shadow_offset_x) >= 0 ||
          COLORTRANSPARENT(m_frame->style.shadow_color))
             ? m_frame->layout.offset_x
             : (m_frame->layout.offset_x / 2);
    if (adj)
      y -= (DPI_SCALE(m_frame->style.shadow_offset_y) > 0 ||
            COLORTRANSPARENT(m_frame->style.shadow_color))
               ? m_frame->layout.offset_y
               : (m_frame->layout.offset_y / 2);
  }
  if (m_frame->style.layout_type == UIStyle::LAYOUT_VERTICAL_TEXT &&
      !m_frame->style.vertical_text_left_to_right) {
    x += m_frame->layout.offset_x - width;
    if (DPI_SCALE(m_frame->style.shadow_offset_x) < 0)
      x += m_frame->layout.offset_x;
  }
  if (adj)
    m_istorepos = false;
  if (x > rcWorkArea.right)
    x = rcWorkArea.right;
  if (x < rcWorkArea.left)
    x = rcWorkArea.left;
  if (y > rcWorkArea.bottom || m_sticky) {
    if (!m_sticky)
      m_sticky = true;
    y = m_inputPos.top - height - 6;
    if (DPI_SCALE(m_frame->style.shadow_radius) &&
        DPI_SCALE(m_frame->style.shadow_offset_y) > 0)
      y -= DPI_SCALE(m_frame->style.shadow_offset_y);
    m_istorepos = (m_frame->style.vertical_auto_reverse &&
                   m_frame->style.layout_type == UIStyle::LAYOUT_VERTICAL);
    if (DPI_SCALE(m_frame->style.shadow_radius) > 0)
      y += (DPI_SCALE(m_frame->style.shadow_offset_y) < 0 ||
            COLORTRANSPARENT(m_frame->style.shadow_color))
               ? m_frame->layout.offset_y
               : (m_frame->layout.offset_y / 2);
  }
  if (y < rcWorkArea.top)
    y = rcWorkArea.top;
  m_inputPos.bottom = y;
  SetWindowPos(m_hWnd, HWND_TOPMOST, x, y, 0, 0,
               SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOREDRAW);
}

static HBITMAP CopyDCToBitmap(HDC hDC, LPRECT lpRect) {
  if (!hDC || !lpRect || IsRectEmpty(lpRect))
    return NULL;
  int nWidth = lpRect->right - lpRect->left;
  int nHeight = lpRect->bottom - lpRect->top;
  HDC hMemDC = CreateCompatibleDC(hDC);
  if (!hMemDC)
    return NULL;
  HBITMAP hBitmap = CreateCompatibleBitmap(hDC, nWidth, nHeight);
  if (!hBitmap) {
    DeleteDC(hMemDC);
    return NULL;
  }
  HBITMAP hOldBitmap = (HBITMAP)SelectObject(hMemDC, hBitmap);
  StretchBlt(hMemDC, 0, 0, nWidth, nHeight, hDC, lpRect->left, lpRect->top,
             nWidth, nHeight, SRCCOPY);
  SelectObject(hMemDC, hOldBitmap);
  DeleteDC(hMemDC);
  return hBitmap;
}

void WeaselPanel::_CaptureRect(RECT& rect) {
  HDC ScreenDC = ::GetDC(NULL);
  RECT rc_screen = rect;
  ::MapWindowPoints(m_hWnd, HWND_DESKTOP, reinterpret_cast<LPPOINT>(&rc_screen),
                    2);
  // capture input window
  if (::OpenClipboard(m_hWnd)) {
    HBITMAP bmp = CopyDCToBitmap(ScreenDC, &rc_screen);
    EmptyClipboard();
    HANDLE result = SetClipboardData(CF_BITMAP, bmp);
    CloseClipboard();
    if (!result && bmp) {
      DeleteObject(bmp);
    }
  }
  ::ReleaseDC(NULL, ScreenDC);
}

void WeaselPanel::OnDestroy() {
  // ensure timers are cleared and then reset state
  _ClearTimers();
  if (GetCapture() == m_hWnd)
    ReleaseCapture();

  m_hoverIndex = -1;
  m_bar_scale = 1.0f;
  m_frame.reset();
  presented_frame_.reset();
  pressed_frame_.reset();
  pressed_index_ = -1;
  ++m_layoutGeneration;
  // The next HWND starts with a small placeholder size.
  m_refreshPending = false;
  m_lastWindowWidth = -1;
  m_lastWindowHeight = -1;
  m_sticky = false;
  m_dragging = false;
}

HRESULT WeaselPanel::OnScroll(UINT uMsg, WPARAM wParam, LPARAM lParam) {
  if (m_preview_mode)
    return 0;
  const int delta = GET_WHEEL_DELTA_WPARAM(wParam);
  if (const auto frame = interactive_frame(); frame && delta != 0) {
    dispatch_event({frame->revision, delta < 0 ? candidate_action::scroll_down
                                               : candidate_action::scroll_up});
  }
  return 0;
}

LRESULT WeaselPanel::OnMouseMove(UINT uMsg, WPARAM wParam, LPARAM lParam) {
  if (m_preview_mode) {
    if (m_dragging) {
      POINT point{};
      GetCursorPos(&point);
      const int dx = point.x - m_drag_start.x;
      const int dy = point.y - m_drag_start.y;
      SetWindowPos(m_hWnd, nullptr, m_drag_window.left + dx,
                   m_drag_window.top + dy, 0, 0,
                   SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOZORDER);
    }
    return 0;
  }
  const auto frame = interactive_frame();
  if (!frame || !m_pD2D || frame->hidden ||
      frame->style.hover_type == UIStyle::NONE)
    return 0;
  const POINT point(GET_X_LPARAM(lParam), GET_Y_LPARAM(lParam));
  bool hovered = false;
  bool hover_index_change = false;
  POINT screen = point;
  ClientToScreen(m_hWnd, &screen);
  if (points_equal(screen, m_lastCursorPos))
    return 0;
  m_lastCursorPos = screen;
  const auto scale = frame->dpi_scale;
  const auto offsets = calculate_offsets(*frame, scale, m_istorepos);
  for (int i = 0; i < frame->count(); ++i) {
    const auto rect = candidate_hit_rect(*frame, offsets, scale, i);
    if (!::PtInRect(&rect, point))
      continue;
    hovered = true;
    if (i != frame->context.cinfo.highlighted) {
      if (frame->style.hover_type == UIStyle::HILITE) {
        if (dispatch_event({frame->revision, candidate_action::highlight,
                            static_cast<std::size_t>(i)}))
          return 0;  // callback may publish another frame or close the HWND
      } else if (m_hoverIndex != i) {
        m_hoverIndex = i;
        hover_index_change = true;
      }
    } else if (frame->style.hover_type == UIStyle::SEMI_HILITE &&
               m_hoverIndex != -1) {
      m_hoverIndex = -1;
      hover_index_change = true;
    }
  }
  if (!hovered && m_hoverIndex >= 0) {
    m_hoverIndex = -1;
    hover_index_change = true;
  }
  if (hover_index_change)
    RedrawWindow();
  return 0;
}

LRESULT WeaselPanel::OnMouseActive(UINT uMsg, WPARAM wParam, LPARAM lParam) {
  return MA_NOACTIVATE;
}

LRESULT WeaselPanel::OnLeftClickUp(UINT uMsg, WPARAM wParam, LPARAM lParam) {
  if (m_preview_mode) {
    if (m_dragging) {
      m_dragging = false;
      ReleaseCapture();
      // A click without a drag reattaches the preview to its parent dialog.
      POINT point{};
      GetCursorPos(&point);
      const int dx = point.x - m_drag_start.x;
      const int dy = point.y - m_drag_start.y;
      const int cx = GetSystemMetrics(SM_CXDRAG);
      const int cy = GetSystemMetrics(SM_CYDRAG);
      if (dx > -cx && dx < cx && dy > -cy && dy < cy) {
        m_preview_detached = false;
        RepositionPreview();
      }
    }
    return 0;
  }
  const auto frame = interactive_frame();
  const auto pressed = std::exchange(pressed_frame_, {});
  const int index = std::exchange(pressed_index_, -1);
  if (m_hWnd)
    ::KillTimer(m_hWnd, AUTOREV_TIMER);
  m_bar_scale = 1.0f;
  m_clickTimer = 0;
  if (!frame || !m_pD2D || frame->hidden || !pressed ||
      index != frame->context.cinfo.highlighted ||
      !same_candidate_page(*pressed, *frame)) {
    RedrawWindow();
    return 0;
  }
  const POINT point(GET_X_LPARAM(lParam), GET_Y_LPARAM(lParam));
  const auto scale = frame->dpi_scale;
  const auto offsets = calculate_offsets(*frame, scale, m_istorepos);
  const auto rect = candidate_hit_rect(*frame, offsets, scale, index);
  if (::PtInRect(&rect, point)) {
    const HWND window = m_hWnd;
    if (dispatch_event({frame->revision, candidate_action::select,
                        static_cast<std::size_t>(index)}) &&
        m_hWnd == window && window && !m_status.composing)
      DestroyWindow();
  } else {
    RedrawWindow();
  }
  return 0;
}

LRESULT WeaselPanel::OnLeftClickDown(UINT uMsg, WPARAM wParam, LPARAM lParam) {
  if (m_preview_mode) {
    GetCursorPos(&m_drag_start);
    GetWindowRect(m_hWnd, &m_drag_window);
    m_dragging = true;
    m_preview_detached = true;
    SetCapture(m_hWnd);
    return 0;
  }
  pressed_frame_.reset();
  pressed_index_ = -1;
  const auto frame = interactive_frame();
  if (!frame || !m_pD2D || frame->hidden || frame->count() <= 0)
    return 0;
  const auto scale = frame->dpi_scale;
  const auto offsets = calculate_offsets(*frame, scale, m_istorepos);
  const int highlighted = (frame->context.cinfo.highlighted >= 0 &&
                           frame->context.cinfo.highlighted < frame->count())
                              ? frame->context.cinfo.highlighted
                              : -1;
  POINT point(GET_X_LPARAM(lParam), GET_Y_LPARAM(lParam));
  auto padx = DPI_SCALE(frame->style.hilite_padding_x);
  auto pady = DPI_SCALE(frame->style.hilite_padding_y);
  // capture
  if (frame->style.click_to_capture) {
    RECT rcw{};
    GetClientRect(m_hWnd, &rcw);
    auto recth = highlighted >= 0
                     ? candidate_hit_rect(*frame, offsets, scale, highlighted)
                     : RECT();
    if (::PtInRect(&recth, point))
      _CaptureRect(recth);
    else {
      RECT crc(rcw);
      // if shadow_color transparent, decrease the capture rectangle size
      if (COLORTRANSPARENT(frame->style.shadow_color) &&
          DPI_SCALE(frame->style.shadow_radius) != 0) {
        int shadow_gap = (frame->style.shadow_offset_x == 0 &&
                          frame->style.shadow_offset_y == 0)
                             ? 2 * DPI_SCALE(frame->style.shadow_radius)
                             : DPI_SCALE(frame->style.shadow_radius) +
                                   DPI_SCALE(frame->style.shadow_radius) / 2;
        int ofx =
            padx + abs(DPI_SCALE(frame->style.shadow_offset_x)) + shadow_gap >
                    abs(DPI_SCALE(frame->style.margin_x))
                ? padx + abs(DPI_SCALE(frame->style.shadow_offset_x)) +
                      shadow_gap - abs(DPI_SCALE(frame->style.margin_x))
                : 0;
        int ofy =
            pady + abs(DPI_SCALE(frame->style.shadow_offset_y)) + shadow_gap >
                    abs(DPI_SCALE(frame->style.margin_y))
                ? pady + abs(DPI_SCALE(frame->style.shadow_offset_y)) +
                      shadow_gap - abs(DPI_SCALE(frame->style.margin_y))
                : 0;
        deflate_rect(crc, frame->layout.offset_x - ofx,
                     frame->layout.offset_y - ofy);
      }
      _CaptureRect(crc);
    }
  }
  // page buttons, and click to select
  {
    if (!frame->style.inline_preedit && frame->count() != 0 &&
        COLORNOTTRANSPARENT(frame->style.prevpage_color) &&
        COLORNOTTRANSPARENT(frame->style.nextpage_color)) {
      // click prepage
      if (frame->context.cinfo.currentPage != 0) {
        RECT prc = frame->layout.previous_page;
        if (m_istorepos)
          ::OffsetRect(&prc, 0, offsets.preedit);
        if (::PtInRect(&prc, point)) {
          dispatch_event({frame->revision, candidate_action::previous_page});
          return 0;
        }
      }
      // click nextpage
      if (!frame->context.cinfo.is_last_page) {
        RECT prc = frame->layout.next_page;
        if (m_istorepos)
          ::OffsetRect(&prc, 0, offsets.preedit);
        if (::PtInRect(&prc, point)) {
          dispatch_event({frame->revision, candidate_action::next_page});
          return 0;
        }
      }
    }
    // select by click relative actions
    for (int i = 0; i < frame->count(); ++i) {
      auto rect = candidate_hit_rect(*frame, offsets, scale, i);
      if (::PtInRect(&rect, point)) {
        pressed_frame_ = frame;
        pressed_index_ = i;
        m_bar_scale = 0.8f;
        const HWND window = m_hWnd;
        if (i != frame->context.cinfo.highlighted) {
          dispatch_event({frame->revision, candidate_action::highlight,
                          static_cast<std::size_t>(i)});
        } else {
          RedrawWindow();
        }
        if (m_hWnd == window && window && pressed_frame_)
          m_clickTimer = ::SetTimer(window, AUTOREV_TIMER, 1000, nullptr);
        else
          m_bar_scale = 1.0f;
        return 0;
      }
    }
  }
  return 0;
}

LRESULT CALLBACK WeaselPanel::WindowProc(HWND hwnd,
                                         UINT uMsg,
                                         WPARAM wParam,
                                         LPARAM lParam) {
  if (uMsg == WM_NCCREATE) {
    auto self = static_cast<WeaselPanel*>(
        reinterpret_cast<LPCREATESTRUCT>(lParam)->lpCreateParams);
    SetWindowLongPtr(hwnd, GWLP_USERDATA, reinterpret_cast<LONG_PTR>(self));
  }
  auto self =
      reinterpret_cast<WeaselPanel*>(GetWindowLongPtr(hwnd, GWLP_USERDATA));
  if (self) {
    // The HWND reference is non-owning. Retain its panel for the entire
    // dispatch so an engine callback can destroy/recreate its UI safely.
    if (const auto owner = self->weak_from_this().lock())
      return owner->MsgHandler(hwnd, uMsg, wParam, lParam);
    if (uMsg == WM_NCDESTROY)
      SetWindowLongPtr(hwnd, GWLP_USERDATA, 0);
  }
  return DefWindowProc(hwnd, uMsg, wParam, lParam);
}

LRESULT WeaselPanel::MsgHandler(HWND hwnd,
                                UINT uMsg,
                                WPARAM wParam,
                                LPARAM lParam) {
  switch (uMsg) {
    case WM_WEASEL_REFRESH:
      m_refreshPending = false;
      Refresh();
      return 0;
    case WM_PAINT:
      DoPaint();
      break;
    case WM_DESTROY:
      OnDestroy();
      return 0;
    case WM_NCDESTROY:
      SetWindowLongPtr(hwnd, GWLP_USERDATA, 0);
      m_hWnd = nullptr;
      return DefWindowProc(hwnd, uMsg, wParam, lParam);
    case WM_MOUSEMOVE:
      OnMouseMove(uMsg, wParam, lParam);
      break;
    case WM_MOUSEACTIVATE:
      return OnMouseActive(uMsg, wParam, lParam);
    case WM_MOUSEWHEEL:
      return OnScroll(uMsg, wParam, lParam);
    case WM_LBUTTONUP:
      return OnLeftClickUp(uMsg, wParam, lParam);
    case WM_LBUTTONDOWN:
      return OnLeftClickDown(uMsg, wParam, lParam);
    case WM_DPICHANGED:
      if (IsLoaderLockHeld())
        return 0;
      if (lParam) {
        const auto* rc = reinterpret_cast<const RECT*>(lParam);
        ::SetWindowPos(hwnd, nullptr, rc->left, rc->top, rc->right - rc->left,
                       rc->bottom - rc->top,
                       SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOREDRAW);
      }
      if (m_pD2D && !painting_) {
        m_pD2D->m_style = m_style;
        m_pD2D->InitDpiInfo();
        if (!m_style.font_face.empty())
          m_pD2D->InitDirectWriteResources();
      }
      Refresh();
      return 0;
    case WM_TIMER:
      if (wParam == AUTOREV_TIMER) {
        ::KillTimer(m_hWnd, AUTOREV_TIMER);
        m_clickTimer = 0;
        m_bar_scale = 1.0f;
        InvalidateRect(m_hWnd, nullptr, TRUE);
        return 0;
      } else if (wParam == AUTOHIDE_TIMER) {
        ::KillTimer(m_hWnd, AUTOHIDE_TIMER);
        m_autoHideTimer = 0;
        // hide the panel on auto-hide
        ShowWindow(SW_HIDE);
        return 0;
      }
  }
  return DefWindowProc(hwnd, uMsg, wParam, lParam);
}
