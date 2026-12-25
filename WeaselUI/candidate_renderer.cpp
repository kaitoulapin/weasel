#include "candidate_renderer.h"
#include "d2d.h"

import weasel.log;

namespace weasel {
bool candidate_renderer::draw(D2D& device,
                              const candidate_frame& frame,
                              bool reversed,
                              int hover_index,
                              float bar_scale) {
  if (IsLoaderLockHeld())
    return false;
  if (!device.IsReady()) {
    device.InitDirect2D();
    if (!device.IsReady())
      return false;
  }
  const auto status = device.direct3dDevice
                          ? device.direct3dDevice->GetDeviceRemovedReason()
                          : DXGI_ERROR_DEVICE_REMOVED;
  if (FAILED(status)) {
    weasel::debug_stream() << weasel::hresult_to_string(status);
    device.InitDirect2D();
    if (!device.IsReady())
      return false;
  }
  const auto result =
      device.DrawFrame(frame.model(), reversed, hover_index, bar_scale);
  if (FAILED(result.hr)) {
    if (result.stage != graphics::RenderStage::Begin) {
      weasel::debug_stream()
          << (result.stage == graphics::RenderStage::End ? "EndDraw failed: "
                                                         : "Present failed: ")
          << weasel::hresult_to_string(result.hr);
      DeviceResources::Get().Reset();
      device.InitDirect2D();
    }
    return false;
  }
  return true;
}
}  // namespace weasel
