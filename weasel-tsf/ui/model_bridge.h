#pragma once
#include "weasel_layout_bridge.h"
#include <WeaselIPCData.h>

namespace weasel {
layout_data::FrameContent project_frame_content(const Context& context);
layout_data::FrameStatus project_frame_status(const Status& status);
}  // namespace weasel
