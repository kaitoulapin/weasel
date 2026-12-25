#pragma once

#include <WeaselUI.h>

namespace weasel {
// The UI facade and each active panel share the source model. Window message
// handlers can survive synchronous callbacks that destroy the facade.
struct ui_model {
  Context context;
  Status status;
  UIStyle style;
  UIStyle previous_style;
  bool in_server{};
  UICallbackFunc callback;
};
}  // namespace weasel
