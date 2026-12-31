#pragma once
#include <windows.h>
#include "ui_model.h"
#include "weasel_panel_bridge.h"
#include <memory>
#include <optional>

namespace weasel {
class candidate_frame;

// Legacy TSF facade: only CXX value conversion and callback dispatch remain.
class WeaselPanel : public std::enable_shared_from_this<WeaselPanel> {
 public:
  explicit WeaselPanel(std::shared_ptr<ui_model> model);
  ~WeaselPanel();
  void MoveTo(RECT rc);
  void Refresh();
  [[nodiscard]] bool NeedsRefresh() const;
  // Diagnostic adapter implemented by the native regression fixture.
  [[nodiscard]] std::shared_ptr<const candidate_frame> current_frame() const;
  void RepositionPreview();
  BOOL IsWindow() const;
  void ShowWindow(int command);
  void DestroyWindow();
  void ReleaseAllResources();
  BOOL Create(HWND parent, bool preview_mode = false);
  bool GetIsReposition() const;
  bool IsShown() const;
  HWND hwnd() const;
  void ShowWithTimeout(size_t millisec);
  bool IsCountingDown() const;

 private:
  void Sync();
  const std::shared_ptr<ui_model> model_;
  std::shared_ptr<panel::PanelDispatch> callback_;
  rust::Box<panel::TipPanel> native_;
  std::optional<ipc_context> content_;
  std::optional<ipc_status> status_;
  std::optional<ui_style> style_;
  bool in_server_{};
};
}  // namespace weasel
