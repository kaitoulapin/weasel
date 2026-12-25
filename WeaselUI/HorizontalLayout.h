#pragma once

#include "StandardLayout.h"

namespace weasel {
class HorizontalLayout : public StandardLayout {
 public:
  HorizontalLayout(const UIStyle& style,
                   const Context& context,
                   const Status& status,
                   layout_metrics& metrics)
      : StandardLayout(style, context, status, metrics) {}
  virtual void DoLayout();
};
};  // namespace weasel
