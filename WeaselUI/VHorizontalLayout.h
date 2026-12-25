#pragma once

#include "StandardLayout.h"

namespace weasel {
class VHorizontalLayout : public StandardLayout {
 public:
  VHorizontalLayout(const UIStyle& style,
                    const Context& context,
                    const Status& status,
                    layout_metrics& metrics)
      : StandardLayout(style, context, status, metrics) {}
  virtual void DoLayout();

 private:
  void DoLayoutWithWrap();
};
};  // namespace weasel
