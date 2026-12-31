#pragma once

#include <ui/weasel_ui.h>

namespace weasel {
// The UI facade and each active panel share the source model. Window message
// handlers can survive synchronous callbacks that destroy the facade.
struct ui_model {
  ipc_context context;
  ipc_status status;
  ui_style style;
  ui_style previous_style;
  bool in_server{};
  UICallbackFunc callback;
};
}  // namespace weasel
