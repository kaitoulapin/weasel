#pragma once
#include <windows.h>
#include "weasel_graphics_bridge.h"
#include "loader_lock.h"
#include <WeaselIPCData.h>

namespace weasel {
class TipDevice {
 public:
  explicit TipDevice(const ui_style& style);

  bool AttachWindow(HWND hwnd) {
    return native_->attach(reinterpret_cast<std::intptr_t>(hwnd));
  }
  void InitDirectWriteResources() { native_->configure(); }
  bool IsReady() const { return native_->ready(); }
  bool HasFont() const { return native_->has_font(); }
  float DpiScale() const { return native_->dpi_scale(); }
  void ApplyRecovery(graphics::RecoveryStage stage, HRESULT hr) {
    native_->recover(stage, hr);
  }
  bool OnResize(int width, int height) {
    return native_->resize(width, height);
  }
  void ReleaseWindowResources() { native_->release_window(); }
  bool DrawFrame(const layout_data::CandidateFrame& frame,
                 bool reversed,
                 int hover,
                 float bar,
                 int pressed) {
    return native_->draw_frame(frame, reversed, hover, bar, pressed);
  }
  graphics::TipGraphics& native() { return *native_; }

 private:
  rust::Box<graphics::TipGraphics> native_;
};
}  // namespace weasel
