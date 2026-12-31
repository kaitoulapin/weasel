#pragma once

#include <ipc/model.h>
#include <cstddef>
#include <functional>

namespace weasel {
using ui_callback =
    std::function<void(std::size_t*, std::size_t*, bool*, bool*)>;

// The UI facade and each active panel share the source model. Window message
// handlers can survive synchronous callbacks that destroy the facade.
struct ui_model {
  ipc_context context;
  ipc_status status;
  ui_style style;
  ui_style previous_style;
  bool in_server{};
  ui_callback callback;
};
}  // namespace weasel
