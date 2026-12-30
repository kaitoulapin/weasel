#include "WeaselPanel.h"
#include "d2d_layout_metrics.h"
#include <memory>
#include <utility>
#include <windowsx.h>
#include <wrl/client.h>
#include <wil/resource.h>

import weasel.log;
import weasel.geometry;
import weasel.style.snapshot;

using namespace weasel;

WeaselPanel::WeaselPanel(std::shared_ptr<ui_model> model)
    : model_(std::move(model)),
      m_ctx(model_->context),
      m_status(model_->status),
      m_in_server(model_->in_server),
      m_style(model_->style),
      m_ostyle(model_->previous_style),
      state_(render::new_panel_state()),
      interaction_(layout_data::new_interaction()),
      m_uiCallback(model_->callback),
      native_host_(panel::new_panel_host()),
      external_(graphics::new_external_presenter()) {
  // Only legacy and TSF-presented windows need a local graphics device.
  if (!ExternalMode())
    m_pD2D = std::make_shared<D2D>(m_style);
}

WeaselPanel::~WeaselPanel() {
  if (IsWindow())
    DestroyWindow();
  ReleaseAllResources();
}

bool WeaselPanel::ExternalMode() const {
  return !m_preview_mode && !m_in_server &&
         graphics::renderer_owned_mode(m_style.independent_render_mode);
}

bool WeaselPanel::IsShown() const {
  return ExternalMode() ? external_->shown()
                        : ::IsWindowVisible(hwnd()) != FALSE;
}

void WeaselPanel::SubmitExternal() {
  if (!hwnd() || destroying_ || !state_->show_requested() ||
      !state_->input_valid() || IsLoaderLockHeld())
    return;
  const auto anchor = state_->anchor_rect();
  const auto monitor = panel::monitor_area(anchor);
  if (!monitor.valid)
    return;
  // Use the document window's DPI, not the hidden dispatch window's initial
  // monitor. NOLINTNEXTLINE(cppcoreguidelines-pro-type-reinterpret-cast)
  const auto dpi = panel::window_dpi(
      reinterpret_cast<SSIZE_T>(m_parent ? m_parent : hwnd()));
  auto style = style_data::capture_style(m_style);
  const graphics::ExternalDrawRequest request{
      native_host_->hwnd(), anchor, monitor.work, static_cast<uint32_t>(dpi.y),
      m_style.independent_render_mode};
  // The bridge receives only owned value projections; it queues the immutable
  // snapshot.
  state_->mark_external_anchor_submitted(
      external_->submit(project_frame_content(m_ctx),
                        project_frame_status(m_status), style, request));
}

void WeaselPanel::ReceiveExternal() {
  if (!state_->show_requested() || destroying_)
    return;
  if (external_->shown())
    state_->reveal_after_present();
  const auto action = external_->take_action();
  if (action.action != candidate_action::None)
    dispatch_action(action.action, action.index);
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
    external_->hide();
    state_->cancel_show();
    if (!m_preview_mode &&
        graphics::independent_remote_mode(m_style.independent_render_mode))
      interaction_->unpresented();
    else
      interaction_->cancel_press();
    native_host_->cancel_click();
    native_host_->show(SW_HIDE);
    if (m_pD2D)
      m_pD2D->HideRemoteFrame();
    return;
  }
  if (ExternalMode()) {
    state_->request_show();
    native_host_->show(SW_HIDE);
    SubmitExternal();
    return;
  }
  if (m_pD2D && !m_pD2D->swapChain) {
    m_pD2D->AttachWindow(this->hwnd());
    if (!m_style.font_face.empty())
      m_pD2D->InitDirectWriteResources();
  }
  if (NeedsCaret()) {
    state_->request_show();
    if (!state_->first_presented()) {
      // A hidden HWND need not receive WM_PAINT. Start the first frame
      // explicitly; RemoteFrame will complete it even while still hidden.
      DoPaint();
      return;
    }
  }
  native_host_->show(nCmdShow);
}

void WeaselPanel::DestroyWindow() {
  if (destroying_)
    return;
  destroying_ = true;
  const auto finish = wil::scope_exit([&] { destroying_ = false; });
  // clear timers before releasing window resources
  external_->hide();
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
  external_->hide();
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
  if (IsLoaderLockHeld())
    return;
  if (ExternalMode()) {
    const render::MoveRequest input{{rc.left, rc.top, rc.right, rc.bottom},
                                    m_ctx.cinfo.candies.empty(),
                                    false,
                                    false,
                                    {},
                                    false,
                                    0};
    if (render::move_external(*state_, input) != render::MoveDecision::Ignore)
      SubmitExternal();
    return;
  }
  // The TSF location can arrive before the first layout or HWND exists.
  // Preserve it instead of dropping the valid caret on window recreation.
  if (!this->hwnd() || !m_frame || !m_pD2D) {
    const render::MoveRequest input{{rc.left, rc.top, rc.right, rc.bottom},
                                    true,
                                    false,
                                    false,
                                    {},
                                    false,
                                    0};
    render::move_input(*state_, input);
    return;
  }
  m_redraw_by_monitor_change = false;
  const auto& n = m_frame->native();
  const bool follow = n.style.ascii_tip_follow_cursor && n.context.empty() &&
                      !n.status.composing && n.layout.show_status_icon;
  const auto cursor =
      follow ? panel::cursor_location() : panel::CursorLocation{};
  const render::MoveRequest request{{rc.left, rc.top, rc.right, rc.bottom},
                                    n.context.empty(),
                                    follow,
                                    n.layout.show_status_icon,
                                    cursor.point,
                                    cursor.valid,
                                    follow ? panel::icon_size() : 0};
  const auto decision = render::move_input(*state_, request);
  if (decision == render::MoveDecision::Ignore)
    return;
  if (NeedsCaret() && !state_->first_presented()) {
    remote_adjust_position_ = true;
    const auto monitor = panel::monitor_area(state_->input_rect());
    if (monitor.monitor && monitor.monitor != m_monitor) {
      m_monitor = monitor.monitor;
      Refresh();
    } else if (state_->show_requested()) {
      DoPaint();
    }
    return;
  }
  if (!m_preview_mode &&
      graphics::independent_remote_mode(m_style.independent_render_mode)) {
    remote_adjust_position_ = true;
    const auto monitor = panel::monitor_area(state_->input_rect());
    if (monitor.monitor && monitor.monitor != m_monitor) {
      m_monitor = monitor.monitor;
      Refresh();
    } else {
      RedrawWindow();
    }
    return;
  }
  const bool reversed = state_->reversed();
  _Reposition(true);
  if (decision == render::MoveDecision::RepositionAndRedraw) {
    RedrawWindow();
    return;
  }
  if (m_redraw_by_monitor_change) {
    Refresh();
    return;
  }
  if (m_frame && (reversed != state_->reversed() ||
                  !m_frame->native().context.aux.empty() ||
                  m_frame->native().layout.show_status_icon))
    RedrawWindow();
}

bool WeaselPanel::_ResizeWindow() {
  // SetWindowPos can re-enter Refresh() and replace the owning layout.
  const SIZE size = m_frame->native().layout.size;
  const auto generation = state_->generation();
  const HWND hwnd = this->hwnd();
  // Reject invalid signed dimensions before OnResize converts them to UINT.
  if (size.cx <= 0 || size.cy <= 0) {
    weasel::debug_stream() << "Skipping invalid candidate window size: "
                           << size.cx << "x" << size.cy;
    return false;
  }
  const auto client_rect = native_host_->client_rect();
  if (!state_->resize_needed({size.cx, size.cy}, client_rect,
                             m_pD2D->IsReady()))
    return true;
  if (!native_host_->resize(size.cx, size.cy))
    return false;
  if (!this->hwnd() || this->hwnd() != hwnd || !m_pD2D)
    return false;
  if (generation != state_->generation()) {
    // The outer SetWindowPos may have overwritten the nested refresh's size.
    native_host_->request_refresh();
    return false;
  }
  if (!m_pD2D->OnResize(size.cx, size.cy))
    return false;
  state_->record_size({size.cx, size.cy});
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
  if (ExternalMode()) {
    native_host_->show(SW_HIDE);
    if (m_pD2D) {
      m_pD2D->ReleaseWindowResources();
      DeviceResources::Get().Reset();
      m_pD2D.reset();
    }
    m_frame.reset();
    interaction_->reset();
    SubmitExternal();
    return;
  }
  external_->hide();
  state_->mark_external_anchor_submitted(false);
  if (!m_pD2D)
    m_pD2D = std::make_shared<D2D>(m_style);
  // A local-mode refresh retires the old remote stream even if the HWND
  // stays alive. Re-enabling must negotiate a fresh surface, not reuse a
  // connection to the renderer that was intentionally stopped.
  if (graphics::independent_remote_mode(
          m_pD2D->m_style.independent_render_mode) &&
      !graphics::independent_remote_mode(m_style.independent_render_mode))
    m_pD2D->HideRemoteFrame();
  if (m_pD2D->m_style != m_style)
    m_pD2D->m_style = m_style;
  m_pD2D->AttachWindow(this->hwnd());
  if (!m_style.font_face.empty() &&
      (m_ostyle != m_style || !m_pD2D->pTextFormat || dpi_refresh_pending_))
    m_pD2D->InitDirectWriteResources();
  dpi_refresh_pending_ = false;
  m_ostyle = m_style;
  const auto hr = m_pD2D->DeviceStatus();
  if (hr != S_OK) {
    weasel::debug_stream() << "Device removed detected: "
                           << weasel::hresult_to_string(hr);
    m_pD2D->ApplyRecovery(graphics::RecoveryStage::Refresh, hr);
  }
  d2d_layout_metrics metrics(*m_pD2D);
  const auto input = state_->input_rect();
  const RECT area = is_fullscreen_layout(m_style.layout_type)
                        ? monitor_work_area({input.left, input.top, input.right,
                                             input.bottom})
                        : RECT{};
  const auto previous = m_frame;
  auto next =
      build_candidate_frame(m_ctx, m_status, m_style, m_in_server, area,
                            metrics, state_->next_revision(), previous.get());
  if (!next) {
    m_frame.reset();
    interaction_->clear_current();
    return;
  }
  if (m_frame && m_frame->count() > 0 && next->count() == 0)
    state_->reset_sticky();
  m_frame = std::make_shared<const candidate_frame>(std::move(*next));
  if (interaction_->publish(m_frame->model())) {
    native_host_->cancel_click();
  }
  if (!m_preview_mode &&
      graphics::independent_remote_mode(m_style.independent_render_mode)) {
    // Keep the old HWND extent, position, pixels and hit snapshot while the
    // producer prepares the new revision. InteractionState rejects changed
    // pages and hit geometry; highlight-only revisions must keep the press.
    if (!m_pD2D->RetainsRemoteFrame(m_style.independent_render_mode))
      interaction_->unpresented();
    if (NeedsCaret() && state_->show_requested() && !state_->first_presented())
      DoPaint();
    else
      RedrawWindow();
    return;
  }
  if (!_ResizeWindow())
    return;
  if (m_preview_mode) {
    if (!m_preview_positioned && !m_preview_detached)
      RepositionPreview();
  } else if (!NeedsCaret() || state_->first_presented()) {
    _Reposition();
  }
  if (NeedsCaret() && state_->show_requested() && !state_->first_presented())
    DoPaint();
  else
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
  state_->set_cursor(cursor.valid ? cursor.point
                                  : layout_data::PointerPoint{-1, -1});
  auto dispatch = std::make_shared<panel::PanelDispatch>(weak_from_this());
  // The callback is weakly owned; the Rust HWND retains just the adapter.
  // NOLINTNEXTLINE(cppcoreguidelines-pro-type-reinterpret-cast)
  if (!native_host_->create(reinterpret_cast<std::intptr_t>(parent),
                            preview_mode, std::move(dispatch)))
    return FALSE;
  if (this->hwnd() && !ExternalMode()) {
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

bool WeaselPanel::NeedsCaret() const {
  // Server notifications and detached settings previews are not TSF
  // composition windows and may intentionally show without a caret.
  return !m_in_server && !m_preview_mode && m_status.composing;
}

void WeaselPanel::FinishPresentation(
    const std::shared_ptr<const candidate_frame>& frame,
    HWND window,
    bool reversed) {
  if (!window || this->hwnd() != window || m_frame != frame)
    return;
  interaction_->presented(frame->model(), reversed);
  if (NeedsCaret() && state_->reveal_after_present())
    native_host_->show(SW_SHOWNA);
}

void WeaselPanel::DoPaint() {
  if (ExternalMode()) {
    SubmitExternal();
    return;
  }
  // Retain the published frame even if a nested Windows message replaces it.
  const auto frame = m_frame;
  const auto device = m_pD2D;
  if (!frame || !device || painting_ || destroying_ || IsLoaderLockHeld())
    return;
  const bool gated = NeedsCaret();
  if (gated && (!state_->input_valid() || !state_->show_requested() ||
                !frame->native().status.composing))
    return;
  const bool first = gated && !state_->first_presented();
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
  const auto mode = m_style.independent_render_mode;
  if (!m_preview_mode && graphics::independent_remote_mode(mode)) {
    // The first frame must subtract the shadow padding from the fresh caret
    // regardless of whether a layout notification arrived before presentation.
    // Subsequent redraws reuse the placed popup Y without subtracting twice.
    const auto anchor = state_->anchor_rect();
    const bool adjust = first || remote_adjust_position_;
    const auto input = adjust ? anchor : state_->input_rect();
    const auto monitor = panel::monitor_area(anchor);
    const auto size = frame->native().layout.size;
    const auto position =
        layout_data::position_panel(frame->model(), {input,
                                                     monitor.work,
                                                     {size.cx, size.cy},
                                                     device->m_dpiScaleLayout,
                                                     adjust,
                                                     state_->sticky(),
                                                     state_->reversed()});
    const auto hover = interaction_->hover_index();
    const auto bar = interaction_->bar_scale();
    const auto pressed = interaction_->pressed_index();
    const auto remote =
        device->PrepareRemoteFrame(frame->model(), anchor, monitor.work, mode,
                                   position.reversed, hover, bar, pressed);
    if (remote == graphics::RemoteFrameState::Pending) {
      // Do not cancel the press merely because a highlight/bar redraw is
      // waiting on IPC. The actual presented snapshot remains the hit oracle.
      if (!device->RetainsRemoteFrame(mode))
        interaction_->unpresented();
      return;
    }
    if (remote == graphics::RemoteFrameState::Ready) {
      if (!_ResizeWindow() || m_frame != frame || this->hwnd() != window)
        return;
      // On the first frame the HWND is still hidden at its default origin.
      // Move it before attaching/presenting any pixels. Keep the existing
      // two-phase replacement policy for already-visible candidate frames.
      if (first &&
          (!native_host_->place(position.origin.x, position.origin.y, false) ||
           m_frame != frame || this->hwnd() != window || dpi_refresh_pending_))
        return;
      if (device->DrawRemoteFrame(frame->model(), anchor, monitor.work, mode,
                                  position.reversed, hover, bar, pressed)) {
        remote_adjust_position_ = false;
        state_->positioned(position.sticky, position.reversed,
                           position.origin.y);
        m_monitor = monitor.monitor;
        if (!first)
          native_host_->place(position.origin.x, position.origin.y, false);
        FinishPresentation(frame, window, position.reversed);
        return;
      }
    }
    if (graphics::strict_remote_mode(mode)) {
      device->ClearRemoteFrame();
      interaction_->unpresented();
      return;
    }
    // Actual failure only: legacy presentation remains the recovery path.
    if (!_ResizeWindow() || m_frame != frame || this->hwnd() != window)
      return;
    if (!first)
      _Reposition(remote_adjust_position_);
    remote_adjust_position_ = false;
  }
  if (first &&
      (!_ResizeWindow() || m_frame != frame || this->hwnd() != window ||
       !_Reposition(true) || m_frame != frame || this->hwnd() != window ||
       dpi_refresh_pending_))
    return;
  const bool reversed = state_->reversed();
  if (m_renderer.draw(*device, *frame, reversed, interaction_->hover_index(),
                      interaction_->bar_scale(), interaction_->pressed_index()))
    FinishPresentation(frame, window, reversed);
}

std::shared_ptr<const candidate_frame> WeaselPanel::interactive_frame() const {
  if (destroying_ || !m_frame ||
      !interaction_->can_interact(state_->reversed()))
    return {};
  if (!m_preview_mode &&
      graphics::independent_remote_mode(m_style.independent_render_mode) &&
      (!m_pD2D || !m_pD2D->RetainsRemoteFrame(m_style.independent_render_mode)))
    return {};
  return m_frame;
}

bool WeaselPanel::dispatch_event(candidate_event event) {
  const auto frame = m_frame;
  // The receiver may synchronously update or destroy the window. Keep the
  // callback itself alive through dispatch; never use borrowed event fields.
  if (!this->hwnd() || !frame || !interaction_->accepts(event) || !m_uiCallback)
    return false;
  return dispatch_action(event.action, event.index);
}

bool WeaselPanel::dispatch_action(candidate_action action, size_t index) {
  if (!m_uiCallback || destroying_)
    return false;
  const auto callback = m_uiCallback;
  switch (action) {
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
      bool next = action == candidate_action::NextPage;
      callback(nullptr, nullptr, &next, nullptr);
      break;
    }
    case candidate_action::ScrollUp:
    case candidate_action::ScrollDown: {
      bool down = action == candidate_action::ScrollDown;
      callback(nullptr, nullptr, nullptr, &down);
      break;
    }
  }
  return true;
}

bool WeaselPanel::_Reposition(bool adj) {
  if (!m_frame || !this->hwnd() || !m_pD2D || IsLoaderLockHeld() ||
      (NeedsCaret() && !state_->input_valid()))
    return false;
  // A fresh placement uses the physical caret, never a previously adjusted
  // popup Y (including when a hidden first-paint attempt is retried).
  const auto input = adj ? state_->anchor_rect() : state_->input_rect();
  const auto monitor = panel::monitor_area(state_->anchor_rect());
  if (monitor.monitor && monitor.monitor != m_monitor) {
    m_monitor = monitor.monitor;
    m_redraw_by_monitor_change = true;
  }
  const auto rcWindow = native_host_->window_rect();
  const auto position = layout_data::position_panel(
      m_frame->model(),
      {input,
       monitor.work,
       {rcWindow.right - rcWindow.left, rcWindow.bottom - rcWindow.top},
       m_pD2D->m_dpiScaleLayout,
       adj,
       state_->sticky(),
       state_->reversed()});
  state_->positioned(position.sticky, position.reversed, position.origin.y);
  return native_host_->place(position.origin.x, position.origin.y, false);
}

void WeaselPanel::OnDestroy() {
  external_->hide();
  remote_adjust_position_ = false;
  dpi_refresh_pending_ = false;
  m_frame.reset();
  interaction_->reset();
  state_->reset_window();
}

HRESULT WeaselPanel::OnScroll(UINT uMsg, WPARAM wParam, LPARAM lParam) {
  if (!m_preview_mode && interactive_frame()) {
    const auto event = interaction_->scroll(GET_WHEEL_DELTA_WPARAM(wParam),
                                            state_->reversed());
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
  // This nonactivating window does not capture the mouse. A release outside
  // it may not deliver WM_LBUTTONUP; the next move without MK_LBUTTON
  // must retire the stale press before evaluating hover.
  if (interaction_->has_press() && !(wParam & MK_LBUTTON)) {
    interaction_->cancel_press();
    native_host_->cancel_click();
    RedrawWindow();
  }
  const auto frame = interactive_frame();
  if (!frame || !m_pD2D || frame->native().hidden ||
      frame->native().style.hover_type == UIStyle::NONE)
    return 0;
  const POINT point(GET_X_LPARAM(lParam), GET_Y_LPARAM(lParam));
  const auto position = native_host_->screen_point({point.x, point.y});
  if (!state_->cursor_changed(position))
    return 0;
  const auto decision =
      interaction_->hover({point.x, point.y}, state_->reversed());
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
  native_host_->cancel_click();
  if (destroying_ || !m_pD2D ||
      (!m_preview_mode &&
       graphics::independent_remote_mode(m_style.independent_render_mode) &&
       !m_pD2D->RetainsRemoteFrame(m_style.independent_render_mode))) {
    interaction_->cancel_press();
    RedrawWindow();
    return 0;
  }
  const auto event = interaction_->release(
      {GET_X_LPARAM(lParam), GET_Y_LPARAM(lParam)}, state_->reversed());
  if (event.action == candidate_action::Select) {
    const HWND window = this->hwnd();
    const bool dispatched = dispatch_event(event);
    if (this->hwnd() == window && window) {
      if (dispatched && !m_status.composing)
        DestroyWindow();
      else
        RedrawWindow();
    }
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
  native_host_->cancel_click();
  const auto frame = interactive_frame();
  if (!frame || !m_pD2D || frame->native().hidden || frame->count() <= 0)
    return 0;
  const auto& presentation = frame->model().presentation(state_->reversed());
  const int highlighted =
      (frame->native().context.cinfo.highlighted >= 0 &&
       frame->native().context.cinfo.highlighted < frame->count())
          ? frame->native().context.cinfo.highlighted
          : -1;
  POINT point(GET_X_LPARAM(lParam), GET_Y_LPARAM(lParam));
  if (frame->native().style.click_to_capture) {
    const auto client = native_host_->client_rect();
    const auto hit = highlighted >= 0
                         ? candidate_hit_rect(presentation, highlighted)
                         : RECT{};
    const auto crop = render::capture_region(
        frame->model().style(), frame->model().layout(),
        {hit.left, hit.top, hit.right, hit.bottom}, {point.x, point.y}, client,
        m_pD2D->m_dpiScaleLayout);
    native_host_->capture_rect(crop);
  }
  const auto event = interaction_->press(
      frame->native().revision, {point.x, point.y}, state_->reversed());
  if (event.action == candidate_action::PreviousPage ||
      event.action == candidate_action::NextPage) {
    dispatch_event(event);
    return 0;
  }
  if (interaction_->has_press()) {
    const HWND window = this->hwnd();
    native_host_->arm_click(1000);
    // Highlight on press, but release commits the retained hit index even
    // if the engine response is asynchronous. The callback may re-enter.
    if (event.action == candidate_action::Highlight)
      dispatch_event(event);
    if (this->hwnd() == window && window && interaction_->has_press())
      RedrawWindow();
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
    case Event::RemoteFrame:
      if (ExternalMode()) {
        if (window == hwnd())
          ReceiveExternal();
        return;
      }
      if (window == hwnd() &&
          (::IsWindowVisible(window) || state_->show_requested()))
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
      if (painting_)
        dpi_refresh_pending_ = true;
      if (m_pD2D && !painting_) {
        m_pD2D->m_style = m_style;
        m_pD2D->InitDpiInfo();
        if (!m_style.font_face.empty())
          m_pD2D->InitDirectWriteResources();
      }
      Refresh();
      return;
    case Event::ClickTimer:
      interaction_->end_press_animation();
      RedrawWindow();
      return;
    case Event::ClickReleased:
      interaction_->cancel_press();
      RedrawWindow();
      return;
    case Event::AutoHideTimer:
      ShowWindow(SW_HIDE);
      return;
  }
}
