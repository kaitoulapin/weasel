#include "WeaselPanel.h"
#include "d2d_layout_metrics.h"
#include <memory>
#include <utility>
#include <windowsx.h>
#include <wrl/client.h>
#include <wil/resource.h>

import weasel.log;
import weasel.geometry;

using namespace weasel;

#define DPI_SCALE(t) (int)(t * m_pD2D->m_dpiScaleLayout)
#define COLORTRANSPARENT(color) ((color & 0xff000000) == 0)
#define COLORNOTTRANSPARENT(color) ((color & 0xff000000) != 0)

WeaselPanel::WeaselPanel(std::shared_ptr<ui_model> model)
    : model_(std::move(model)),
      m_ctx(model_->context),
      m_status(model_->status),
      m_in_server(model_->in_server),
      m_style(model_->style),
      m_ostyle(model_->previous_style),
      interaction_(layout_data::new_interaction()),
      m_uiCallback(model_->callback),
      native_host_(panel::new_panel_host()) {
  // Prepare shared graphics resources early to reduce first paint latency.
  m_pD2D = std::make_shared<D2D>(m_style);
}

WeaselPanel::~WeaselPanel() {
  if (IsWindow())
    DestroyWindow();
  ReleaseAllResources();
}

BOOL WeaselPanel::IsWindow() const {
  return native_host_->is_window();
}

HWND WeaselPanel::hwnd() const {
  // NOLINTNEXTLINE(cppcoreguidelines-pro-type-reinterpret-cast)
  return reinterpret_cast<HWND>(native_host_->hwnd());
}

void WeaselPanel::_ClearTimers() {
  native_host_->clear_timers();
}

void WeaselPanel::ShowWithTimeout(size_t millisec) {
  if (!hwnd())
    return;
  ShowWindow(SW_SHOWNA);
  native_host_->arm_auto_hide(static_cast<UINT>(millisec));
}

bool WeaselPanel::IsCountingDown() const {
  return native_host_->counting_down();
}

void WeaselPanel::ShowWindow(int nCmdShow) {
  if (IsLoaderLockHeld())
    return;
  if (nCmdShow == SW_HIDE) {
    interaction_->cancel_press();
    native_host_->cancel_click();
    m_bar_scale = 1.0f;
  }
  native_host_->show(nCmdShow);
  if (m_pD2D) {
    if (nCmdShow != SW_HIDE) {
      // ensure window resources exist when showing
      if (!m_pD2D->swapChain) {
        m_pD2D->AttachWindow(this->hwnd());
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
  native_host_->destroy();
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
  if (!this->hwnd() || !m_frame || !m_pD2D || IsLoaderLockHeld())
    return;
  m_redraw_by_monitor_change = false;
  bool should_reset_sticky = (m_frame->native().context.empty() ||
                              (abs(rc.left - m_inputPos.left) > 50) ||
                              (abs(rc.top - m_inputPos.top) > 50));
  if (should_reset_sticky && m_sticky) {
    m_sticky = false;
    m_inputPos = rc;
    m_inputPos.bottom += 6;
    _Reposition(true);
    RedrawWindow();
    return;
  }
  if (m_frame->native().style.ascii_tip_follow_cursor &&
      m_frame->native().context.empty() &&
      (!m_frame->native().status.composing) &&
      m_frame->native().layout.show_status_icon) {
    const auto cursor = panel::cursor_location();
    if (!cursor.valid)
      return;
    const auto p = cursor.point;
    const int icon_size = panel::icon_size();
    RECT irc{p.x - icon_size, p.y - icon_size, p.x, p.y};
    m_inputPos = irc;
    _Reposition(true);
    RedrawWindow();
  } else if (!(rc.left == m_inputPos.left && rc.bottom != m_inputPos.bottom &&
               abs(rc.bottom - m_inputPos.bottom) < 6) ||
             m_frame->native().layout.show_status_icon) {
    m_inputPos = rc;
    m_inputPos.bottom += 6;
    bool m_istorepos_buf = m_istorepos;
    _Reposition(true);
    if (m_redraw_by_monitor_change) {
      Refresh();
      return;
    }
    if (m_frame && (m_istorepos != m_istorepos_buf ||
                    !m_frame->native().context.aux.empty() ||
                    m_frame->native().layout.show_status_icon)) {
      RedrawWindow();
    }
  }
}

bool WeaselPanel::_ResizeWindow() {
  // SetWindowPos can re-enter Refresh() and replace the owning layout.
  const SIZE size = m_frame->native().layout.size;
  const auto generation = m_layoutGeneration;
  const HWND hwnd = this->hwnd();
  // Reject invalid signed dimensions before OnResize converts them to UINT.
  if (size.cx <= 0 || size.cy <= 0) {
    weasel::debug_stream() << "Skipping invalid candidate window size: "
                           << size.cx << "x" << size.cy;
    return false;
  }
  const auto client_rect = native_host_->client_rect();
  const int client_width = client_rect.right - client_rect.left;
  const int client_height = client_rect.bottom - client_rect.top;
  if (m_lastWindowWidth == size.cx && m_lastWindowHeight == size.cy &&
      client_width == size.cx && client_height == size.cy &&
      m_pD2D->IsReady()) {
    return true;
  }
  if (!native_host_->resize(size.cx, size.cy))
    return false;
  if (!this->hwnd() || this->hwnd() != hwnd || !m_pD2D)
    return false;
  if (generation != m_layoutGeneration) {
    // The outer SetWindowPos may have overwritten the nested refresh's size.
    native_host_->request_refresh();
    return false;
  }
  if (!m_pD2D->OnResize(size.cx, size.cy))
    return false;
  m_lastWindowWidth = size.cx;
  m_lastWindowHeight = size.cy;
  return true;
}

bool WeaselPanel::NeedsRefresh() const {
  return !m_frame || m_frame->native().context != m_ctx ||
         !(m_frame->native().status == m_status) ||
         m_frame->native().style != m_style;
}

void WeaselPanel::Refresh() {
  if (!this->hwnd() || destroying_ || IsLoaderLockHeld())
    return;
  if (painting_) {
    native_host_->request_refresh();
    return;
  }
  if (!m_pD2D)
    m_pD2D = std::make_shared<D2D>(m_style);
  if (m_pD2D->m_style != m_style)
    m_pD2D->m_style = m_style;
  m_pD2D->AttachWindow(this->hwnd());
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
  const auto previous = m_frame;
  auto next =
      build_candidate_frame(m_ctx, m_status, m_style, m_in_server, area,
                            metrics, ++m_layoutGeneration, previous.get());
  if (!next) {
    m_frame.reset();
    interaction_->clear_current();
    return;
  }
  if (m_frame && m_frame->count() > 0 && next->count() == 0)
    m_sticky = false;
  m_frame = std::make_shared<const candidate_frame>(std::move(*next));
  if (interaction_->publish(m_frame->model())) {
    native_host_->cancel_click();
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
  if (!this->hwnd() || !m_preview_mode || m_preview_detached || !m_parent ||
      !m_frame)
    return;
  const auto size = m_frame->native().layout.size;
  // NOLINTNEXTLINE(cppcoreguidelines-pro-type-reinterpret-cast)
  m_preview_positioned = native_host_->reposition_preview(
      reinterpret_cast<std::intptr_t>(m_parent), {size.cx, size.cy});
}

BOOL WeaselPanel::Create(HWND parent, bool preview_mode) {
  if (IsLoaderLockHeld() || painting_ || destroying_)
    return FALSE;
  D2D::ReleaseDeferred();
  if (this->hwnd())
    return !!this->hwnd();
  m_parent = parent;
  m_preview_mode = preview_mode;
  m_preview_positioned = false;
  m_preview_detached = false;
  interaction_->reset_hover();
  const auto cursor = panel::cursor_location();
  m_lastCursorPos =
      cursor.valid ? POINT(cursor.point.x, cursor.point.y) : POINT(-1, -1);
  auto dispatch = std::make_shared<panel::PanelDispatch>(weak_from_this());
  // The callback is weakly owned; the Rust HWND retains just the adapter.
  // NOLINTNEXTLINE(cppcoreguidelines-pro-type-reinterpret-cast)
  if (!native_host_->create(reinterpret_cast<std::intptr_t>(parent),
                            preview_mode, std::move(dispatch)))
    return FALSE;
  if (this->hwnd()) {
    if (!m_pD2D) {
      weasel::debug_stream() << "m_style.font_face: " << m_style.font_face;
      m_pD2D = std::make_shared<D2D>(m_style);
    }
    m_pD2D->m_style = m_style;
    m_pD2D->AttachWindow(this->hwnd());
    if (!m_style.font_face.empty())
      m_pD2D->InitDirectWriteResources();
    m_ostyle = m_style;
  }
  return !!this->hwnd();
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
    else if (release_window && m_pD2D && !this->hwnd())
      m_pD2D->ReleaseWindowResources();
  });
  const auto window = this->hwnd();
  const bool reversed = m_istorepos;
  if (m_renderer.draw(*device, *frame, reversed, interaction_->hover_index(),
                      m_bar_scale) &&
      window && this->hwnd() == window) {
    interaction_->presented(frame->model(), reversed);
  }
}

std::shared_ptr<const candidate_frame> WeaselPanel::interactive_frame() const {
  if (destroying_ || !m_frame || !interaction_->can_interact(m_istorepos))
    return {};
  return m_frame;
}

bool WeaselPanel::dispatch_event(candidate_event event) {
  const auto frame = m_frame;
  // The receiver may synchronously update or destroy the window. Keep the
  // callback itself alive through dispatch; never use borrowed event fields.
  if (!this->hwnd() || !frame || !interaction_->accepts(event) || !m_uiCallback)
    return false;
  const auto callback = m_uiCallback;
  auto index = event.index;
  switch (event.action) {
    case candidate_action::None:
    default:
      return false;
    case candidate_action::Select:
      callback(&index, nullptr, nullptr, nullptr);
      break;
    case candidate_action::Highlight:
      callback(nullptr, &index, nullptr, nullptr);
      break;
    case candidate_action::PreviousPage:
    case candidate_action::NextPage: {
      bool next = event.action == candidate_action::NextPage;
      callback(nullptr, nullptr, &next, nullptr);
      break;
    }
    case candidate_action::ScrollUp:
    case candidate_action::ScrollDown: {
      bool down = event.action == candidate_action::ScrollDown;
      callback(nullptr, nullptr, nullptr, &down);
      break;
    }
  }
  return true;
}

void WeaselPanel::_Reposition(bool adj) {
  if (!m_frame || !this->hwnd() || !m_pD2D || IsLoaderLockHeld())
    return;
  const auto monitor = panel::monitor_area(
      {m_inputPos.left, m_inputPos.top, m_inputPos.right, m_inputPos.bottom});
  if (monitor.monitor && monitor.monitor != m_monitor) {
    m_monitor = monitor.monitor;
    m_redraw_by_monitor_change = true;
  }
  const auto rcWorkArea = monitor.work;
  const auto rcWindow = native_host_->window_rect();
  const auto position = layout_data::position_panel(
      m_frame->model(),
      {{m_inputPos.left, m_inputPos.top, m_inputPos.right, m_inputPos.bottom},
       {rcWorkArea.left, rcWorkArea.top, rcWorkArea.right, rcWorkArea.bottom},
       {rcWindow.right - rcWindow.left, rcWindow.bottom - rcWindow.top},
       m_pD2D->m_dpiScaleLayout,
       adj,
       m_sticky,
       m_istorepos});
  m_sticky = position.sticky;
  m_istorepos = position.reversed;
  m_inputPos.bottom = position.origin.y;
  native_host_->place(position.origin.x, position.origin.y, false);
}

void WeaselPanel::_CaptureRect(RECT& rect) {
  native_host_->capture_rect({rect.left, rect.top, rect.right, rect.bottom});
}

void WeaselPanel::OnDestroy() {
  // ensure timers are cleared and then reset state

  m_bar_scale = 1.0f;
  m_frame.reset();
  interaction_->reset();
  ++m_layoutGeneration;
  // The next HWND starts with a small placeholder size.
  m_lastWindowWidth = -1;
  m_lastWindowHeight = -1;
  m_sticky = false;
}

HRESULT WeaselPanel::OnScroll(UINT uMsg, WPARAM wParam, LPARAM lParam) {
  if (!m_preview_mode && interactive_frame()) {
    const auto event =
        interaction_->scroll(GET_WHEEL_DELTA_WPARAM(wParam), m_istorepos);
    if (event.action != candidate_action::None)
      dispatch_event(event);
  }
  return 0;
}

LRESULT WeaselPanel::OnMouseMove(UINT uMsg, WPARAM wParam, LPARAM lParam) {
  if (m_preview_mode) {
    native_host_->move_drag();
    return 0;
  }
  const auto frame = interactive_frame();
  if (!frame || !m_pD2D || frame->native().hidden ||
      frame->native().style.hover_type == UIStyle::NONE)
    return 0;
  const POINT point(GET_X_LPARAM(lParam), GET_Y_LPARAM(lParam));
  const auto position = native_host_->screen_point({point.x, point.y});
  const POINT screen{position.x, position.y};
  if (points_equal(screen, m_lastCursorPos))
    return 0;
  m_lastCursorPos = screen;
  const auto decision = interaction_->hover({point.x, point.y}, m_istorepos);
  if (decision.event.action != candidate_action::None &&
      dispatch_event(decision.event))
    return 0;  // callback may publish another frame or close the HWND
  if (decision.redraw)
    RedrawWindow();
  return 0;
}

LRESULT WeaselPanel::OnLeftClickUp(UINT uMsg, WPARAM wParam, LPARAM lParam) {
  if (m_preview_mode) {
    if (native_host_->end_drag()) {
      m_preview_detached = false;
      RepositionPreview();
    }
    return 0;
  }
  const auto frame = interactive_frame();
  native_host_->cancel_click();
  m_bar_scale = 1.0f;
  if (!frame || !m_pD2D) {
    interaction_->cancel_press();
    RedrawWindow();
    return 0;
  }
  const auto event = interaction_->release(
      {GET_X_LPARAM(lParam), GET_Y_LPARAM(lParam)}, m_istorepos);
  if (event.action == candidate_action::Select) {
    const HWND window = this->hwnd();
    if (dispatch_event(event) && this->hwnd() == window && window &&
        !m_status.composing)
      DestroyWindow();
  } else {
    RedrawWindow();
  }
  return 0;
}

LRESULT WeaselPanel::OnLeftClickDown(UINT uMsg, WPARAM wParam, LPARAM lParam) {
  if (m_preview_mode) {
    if (native_host_->begin_drag())
      m_preview_detached = true;
    return 0;
  }
  interaction_->cancel_press();
  const auto frame = interactive_frame();
  if (!frame || !m_pD2D || frame->native().hidden || frame->count() <= 0)
    return 0;
  const auto& presentation = frame->model().presentation(m_istorepos);
  const int highlighted =
      (frame->native().context.cinfo.highlighted >= 0 &&
       frame->native().context.cinfo.highlighted < frame->count())
          ? frame->native().context.cinfo.highlighted
          : -1;
  POINT point(GET_X_LPARAM(lParam), GET_Y_LPARAM(lParam));
  auto padx = DPI_SCALE(frame->native().style.hilite_padding_x);
  auto pady = DPI_SCALE(frame->native().style.hilite_padding_y);
  // capture
  if (frame->native().style.click_to_capture) {
    const auto client = native_host_->client_rect();
    const RECT rcw{client.left, client.top, client.right, client.bottom};
    auto recth = highlighted >= 0
                     ? candidate_hit_rect(presentation, highlighted)
                     : RECT();
    if (::PtInRect(&recth, point))
      _CaptureRect(recth);
    else {
      RECT crc(rcw);
      // if shadow_color transparent, decrease the capture rectangle size
      if (COLORTRANSPARENT(frame->native().style.shadow_color) &&
          DPI_SCALE(frame->native().style.shadow_radius) != 0) {
        int shadow_gap =
            (frame->native().style.shadow_offset_x == 0 &&
             frame->native().style.shadow_offset_y == 0)
                ? 2 * DPI_SCALE(frame->native().style.shadow_radius)
                : DPI_SCALE(frame->native().style.shadow_radius) +
                      DPI_SCALE(frame->native().style.shadow_radius) / 2;
        int ofx =
            padx + abs(DPI_SCALE(frame->native().style.shadow_offset_x)) +
                        shadow_gap >
                    abs(DPI_SCALE(frame->native().style.margin_x))
                ? padx + abs(DPI_SCALE(frame->native().style.shadow_offset_x)) +
                      shadow_gap -
                      abs(DPI_SCALE(frame->native().style.margin_x))
                : 0;
        int ofy =
            pady + abs(DPI_SCALE(frame->native().style.shadow_offset_y)) +
                        shadow_gap >
                    abs(DPI_SCALE(frame->native().style.margin_y))
                ? pady + abs(DPI_SCALE(frame->native().style.shadow_offset_y)) +
                      shadow_gap -
                      abs(DPI_SCALE(frame->native().style.margin_y))
                : 0;
        deflate_rect(crc, frame->native().layout.offset_x - ofx,
                     frame->native().layout.offset_y - ofy);
      }
      _CaptureRect(crc);
    }
  }
  const auto event = interaction_->press(frame->native().revision,
                                         {point.x, point.y}, m_istorepos);
  if (event.action == candidate_action::PreviousPage ||
      event.action == candidate_action::NextPage) {
    dispatch_event(event);
    return 0;
  }
  if (interaction_->has_press()) {
    m_bar_scale = 0.8f;
    const HWND window = this->hwnd();
    if (event.action == candidate_action::Highlight)
      dispatch_event(event);
    else
      RedrawWindow();
    if (this->hwnd() == window && window && interaction_->has_press())
      native_host_->arm_click(1000);
    else
      m_bar_scale = 1.0f;
  }
  return 0;
}

void panel::PanelDispatch::dispatch(Event event,
                                    SSIZE_T hwnd,
                                    std::size_t wparam,
                                    SSIZE_T lparam) const noexcept {
  // The callback can synchronously close and release the entire UI. Retain
  // a strong reference only for the duration of this dispatch.
  if (const auto owner = owner_.lock()) {
    try {
      // NOLINTNEXTLINE(cppcoreguidelines-pro-type-reinterpret-cast)
      owner->HandleEvent(event, reinterpret_cast<HWND>(hwnd), wparam, lparam);
    } catch (...) {
      // Native exceptions cannot cross the Win32 / Rust boundary.
    }
  }
}

void WeaselPanel::HandleEvent(panel::Event event,
                              HWND window,
                              WPARAM wParam,
                              LPARAM lParam) {
  using panel::Event;
  switch (event) {
    case Event::Refresh:
      Refresh();
      return;
    case Event::Paint:
      DoPaint();
      return;
    case Event::Destroy:
      OnDestroy();
      return;
    case Event::MouseMove:
      OnMouseMove(WM_MOUSEMOVE, wParam, lParam);
      return;
    case Event::MouseWheel:
      OnScroll(WM_MOUSEWHEEL, wParam, lParam);
      return;
    case Event::MouseUp:
      OnLeftClickUp(WM_LBUTTONUP, wParam, lParam);
      return;
    case Event::MouseDown:
      OnLeftClickDown(WM_LBUTTONDOWN, wParam, lParam);
      return;
    case Event::DpiChanged:
      if (IsLoaderLockHeld())
        return;
      if (lParam) {
        const auto* rc = reinterpret_cast<const RECT*>(lParam);
        native_host_->apply_dpi_rect(
            {rc->left, rc->top, rc->right, rc->bottom});
      }
      if (m_pD2D && !painting_) {
        m_pD2D->m_style = m_style;
        m_pD2D->InitDpiInfo();
        if (!m_style.font_face.empty())
          m_pD2D->InitDirectWriteResources();
      }
      Refresh();
      return;
    case Event::ClickTimer:
      m_bar_scale = 1.0f;
      RedrawWindow();
      return;
    case Event::AutoHideTimer:
      ShowWindow(SW_HIDE);
      return;
  }
}
