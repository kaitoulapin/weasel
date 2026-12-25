#pragma once

#include "StandardLayout.h"

namespace weasel {
class FullScreenLayout : public StandardLayout {
 public:
  FullScreenLayout(const UIStyle& style,
                   const Context& context,
                   const Status& status,
                   RECT work_area,
                   std::unique_ptr<Layout> layout,
                   layout_metrics& metrics)
      : StandardLayout(style, context, status, metrics),
        work_area_(work_area),
        m_layout(std::move(layout)) {}

  virtual void DoLayout();

 private:
  bool AdjustFontPoint(const RECT& workArea, int& step);

  const RECT work_area_;
  std::unique_ptr<Layout> m_layout;
};
};  // namespace weasel
