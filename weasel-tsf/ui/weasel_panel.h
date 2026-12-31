#pragma once
#include <windows.h>
#include "ui_model.h"
#include "weasel_panel_bridge.h"
#include <memory>
#include <optional>

namespace weasel {
class candidate_frame;

// Legacy TSF facade: only CXX value conversion and callback dispatch remain.
class weasel_panel : public std::enable_shared_from_this<weasel_panel> {
 public:
  explicit weasel_panel(std::shared_ptr<ui_model> model);
  ~weasel_panel();
  weasel_panel(const weasel_panel&) = delete;
  weasel_panel& operator=(const weasel_panel&) = delete;
  weasel_panel(weasel_panel&&) = delete;
  weasel_panel& operator=(weasel_panel&&) = delete;
  void move_to(RECT rc);
  void refresh();
  [[nodiscard]] bool needs_refresh() const;
  // Diagnostic adapter implemented by the native regression fixture.
  [[nodiscard]] std::shared_ptr<const candidate_frame> current_frame() const;
  void reposition_preview();
  BOOL is_window() const;
  void show_window(int command);
  void destroy_window();
  void release_all_resources();
  BOOL create(HWND parent, bool preview_mode = false);
  bool is_reversed() const;
  bool is_shown() const;
  HWND hwnd() const;
  void show_with_timeout(size_t millisec);
  bool is_counting_down() const;

 private:
  void sync();
  const std::shared_ptr<ui_model> model_;
  std::shared_ptr<panel::panel_dispatch> callback_;
  rust::Box<panel::TipPanel> native_;
  std::optional<ipc_context> content_;
  std::optional<ipc_status> status_;
  std::optional<ui_style> style_;
  bool in_server_{};
};
}  // namespace weasel
