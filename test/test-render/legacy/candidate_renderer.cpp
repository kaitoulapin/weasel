#include "candidate_renderer.h"
#include "d2d.h"

import weasel.log;

namespace weasel {
bool candidate_renderer::draw(D2D& device,
                              const candidate_frame& frame,
                              bool reversed,
                              int hover_index,
                              float bar_scale,
                              int highlighted_override) {
  if (is_loader_lock_held())
    return false;
  if (!device.IsReady()) {
    device.InitDirect2D();
    if (!device.IsReady())
      return false;
  }
  const auto status = device.DeviceStatus();
  if (FAILED(status)) {
    weasel::debug_stream() << weasel::hresult_to_string(status);
    device.ApplyRecovery(graphics::RecoveryStage::BeforeDraw, status);
    if (!device.IsReady())
      return false;
  }
  const auto result = device.DrawFrame(frame.model(), reversed, hover_index,
                                       bar_scale, highlighted_override);
  if (FAILED(result.hr)) {
    if (result.stage != graphics::RenderStage::Begin) {
      weasel::debug_stream()
          << (result.stage == graphics::RenderStage::End ? "EndDraw failed: "
                                                         : "Present failed: ")
          << weasel::hresult_to_string(result.hr);
      device.ApplyRecovery(result.stage == graphics::RenderStage::End
                               ? graphics::RecoveryStage::DrawEnd
                               : graphics::RecoveryStage::Present,
                           result.hr);
    }
    return false;
  }
  return true;
}
}  // namespace weasel
