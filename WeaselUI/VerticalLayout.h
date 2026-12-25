#pragma once

#include "StandardLayout.h"

namespace weasel {
class VerticalLayout : public StandardLayout {
 public:
  VerticalLayout(const UIStyle& style,
                 const Context& context,
                 const Status& status,
                 layout_metrics& metrics)
      : StandardLayout(style, context, status, metrics) {}
  virtual void DoLayout();
};
};  // namespace weasel
