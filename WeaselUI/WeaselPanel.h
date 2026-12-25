#pragma once
#include "ui_model.h"

#include "candidate_renderer.h"
#include "d2d.h"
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
  bool GetIsReposition() { return m_istorepos; }

  static const int AUTOREV_TIMER = 20241209;
  static const int AUTOHIDE_TIMER = 20241107;

  HWND hwnd() const;

 private:
  void RedrawWindow() {
    if (m_hWnd)
      InvalidateRect(m_hWnd, nullptr, true);
  }
  bool _ResizeWindow();
  void _Reposition(bool adj = false);
  [[nodiscard]] std::shared_ptr<const candidate_frame> interactive_frame()
      const;
  bool dispatch_event(candidate_event event);
  void _CaptureRect(RECT& rect);

  void DoPaint();
  void OnDestroy();
  HRESULT OnScroll(UINT uMsg, WPARAM wParam, LPARAM lParam);
  LRESULT OnMouseMove(UINT uMsg, WPARAM wParam, LPARAM lParam);
  LRESULT OnMouseActive(UINT uMsg, WPARAM wParam, LPARAM lParam);
  LRESULT OnLeftClickUp(UINT uMsg, WPARAM wParam, LPARAM lParam);
  LRESULT OnLeftClickDown(UINT uMsg, WPARAM wParam, LPARAM lParam);

  LRESULT MsgHandler(HWND hwnd, UINT uMsg, WPARAM wParam, LPARAM lParam);
  static LRESULT CALLBACK WindowProc(HWND hwnd,
                                     UINT uMsg,
                                     WPARAM wParam,
                                     LPARAM lParam);

  // helper to clear any active timers
  void _ClearTimers();

  RECT m_inputPos{0, 0, 0, 0};
  POINT m_lastCursorPos = {-1, -1};

  const std::shared_ptr<ui_model> model_;
  const Context& m_ctx;
  const Status& m_status;
  const bool& m_in_server;
  const UIStyle& m_style;
  UIStyle& m_ostyle;

  int m_hoverIndex = -1;
  bool m_istorepos = false;
  bool m_sticky = false;
  float m_bar_scale = 1.0f;
  HMONITOR m_hMonitor = NULL;
  bool m_redraw_by_monitor_change = false;
  // ------------------------------------------------------------
  an<D2D> m_pD2D;
  std::shared_ptr<const candidate_frame> m_frame;
  std::shared_ptr<const candidate_frame> presented_frame_;
  bool presented_reversed_{};
  candidate_renderer m_renderer;
  std::shared_ptr<const candidate_frame> pressed_frame_;
  int pressed_index_ = -1;
  const UICallbackFunc& m_uiCallback;
  // window handle and per-instance click timer
  HWND m_hWnd;
  HINSTANCE m_windowClassInstance = nullptr;
  HWND m_parent = nullptr;
  bool m_preview_mode = false;
  bool m_preview_positioned = false;
  bool m_preview_detached = false;
  bool m_dragging = false;
  POINT m_drag_start{0, 0};
  RECT m_drag_window{0, 0, 0, 0};
  UINT_PTR m_clickTimer = 0;
  UINT_PTR m_autoHideTimer = 0;
  int m_lastWindowWidth = -1;
  int m_lastWindowHeight = -1;
  std::uint64_t m_layoutGeneration = 0;
  bool m_refreshPending = false;
  bool painting_ = false;
  bool destroying_ = false;
  bool release_window_pending_ = false;
  bool release_all_pending_ = false;

 public:
  void ShowWithTimeout(size_t millisec);
  bool IsCountingDown() const;
};
}  // namespace weasel
