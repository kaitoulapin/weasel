#pragma once
#include "ui_model.h"

#include "candidate_renderer.h"
#include "d2d.h"
#include "weasel_panel_bridge.h"
#include "weasel_render_bridge.h"
#include <string>

namespace weasel {

class WeaselPanel : public std::enable_shared_from_this<WeaselPanel> {
 public:
  explicit WeaselPanel(std::shared_ptr<ui_model> model);
  ~WeaselPanel();
  void MoveTo(RECT rc);
  void Refresh();
  [[nodiscard]] bool NeedsRefresh() const;
  [[nodiscard]] std::shared_ptr<const candidate_frame> current_frame() const {
    return m_frame;
  }
  void RepositionPreview();

  BOOL IsWindow() const;
  void ShowWindow(int nCmdShow);
  void DestroyWindow();
  // release all resources associated with this panel (window + shared devices)
  void ReleaseAllResources();
  BOOL Create(HWND parent, bool preview_mode = false);
  void SetPreviewMode(bool enabled) { m_preview_mode = enabled; }
  bool GetIsReposition() {
    return ExternalMode() ? external_->reversed() : state_->reversed();
  }
  bool IsShown() const;

  HWND hwnd() const;

 private:
  friend class panel::PanelDispatch;
  void RedrawWindow() { native_host_->invalidate(); }
  bool _ResizeWindow();
  bool _Reposition(bool adj = false);
  [[nodiscard]] bool NeedsCaret() const;
  void FinishPresentation(const std::shared_ptr<const candidate_frame>& frame,
                          HWND window,
                          bool reversed);
  [[nodiscard]] std::shared_ptr<const candidate_frame> interactive_frame()
      const;
  bool dispatch_event(candidate_event event);
  bool dispatch_action(candidate_action action, size_t index);
  [[nodiscard]] bool ExternalMode() const;
  void SubmitExternal();
  void ReceiveExternal();

  void DoPaint();
  void OnDestroy();
  HRESULT OnScroll(UINT uMsg, WPARAM wParam, LPARAM lParam);
  LRESULT OnMouseMove(UINT uMsg, WPARAM wParam, LPARAM lParam);
  LRESULT OnLeftClickUp(UINT uMsg, WPARAM wParam, LPARAM lParam);
  LRESULT OnLeftClickDown(UINT uMsg, WPARAM wParam, LPARAM lParam);

  void HandleEvent(panel::Event event,
                   HWND window,
                   WPARAM wParam,
                   LPARAM lParam);

  // helper to clear any active timers
  void _ClearTimers();

  const std::shared_ptr<ui_model> model_;
  const Context& m_ctx;
  const Status& m_status;
  const bool& m_in_server;
  const UIStyle& m_style;
  UIStyle& m_ostyle;

  rust::Box<render::PanelState> state_;
  std::intptr_t m_monitor = 0;
  bool m_redraw_by_monitor_change = false;
  // ------------------------------------------------------------
  an<D2D> m_pD2D;
  std::shared_ptr<const candidate_frame> m_frame;
  rust::Box<layout_data::InteractionState> interaction_;
  candidate_renderer m_renderer;
  const UICallbackFunc& m_uiCallback;
  rust::Box<panel::PanelHost> native_host_;
  rust::Box<graphics::ExternalPresenter> external_;
  HWND m_parent = nullptr;
  bool m_preview_mode = false;
  bool m_preview_positioned = false;
  bool m_preview_detached = false;
  bool remote_adjust_position_ = false;
  bool dpi_refresh_pending_ = false;
  bool painting_ = false;
  bool destroying_ = false;
  bool release_window_pending_ = false;
  bool release_all_pending_ = false;

 public:
  void ShowWithTimeout(size_t millisec);
  bool IsCountingDown() const;
};
}  // namespace weasel
