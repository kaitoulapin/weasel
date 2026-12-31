#include "tip_device.h"

import weasel.style.snapshot;

namespace weasel {
TipDevice::TipDevice(const ui_style& style)
    : native_(graphics::new_tip_graphics()) {
  native_->set_style(style_data::capture_style(style));
}
}  // namespace weasel
