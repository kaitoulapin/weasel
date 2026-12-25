#pragma once

#include "candidate_frame.h"

#include <string>
#include <wil/resource.h>

namespace weasel {
// Existing native graphics backend; not a new public type.
struct D2D;  // NOLINT(readability-identifier-naming)

// Direct2D/DirectWrite adapter. It consumes only a value frame and transient
// visual interaction state; no Engine/UI/WeaselPanel reference is retained.
class candidate_renderer {
 public:
  [[nodiscard]] bool draw(D2D& device,
                          const candidate_frame& frame,
                          bool reversed,
                          int hover_index,
                          float bar_scale);

 private:
  class paint_pass;
  struct icon_slot {
    std::wstring path;
    wil::unique_hicon owned;
    HICON shared{};

    HICON resolve(const std::wstring& file, UINT fallback);
  };
  HICON status_icon(layout_data::IconRole role, const style_data::Style& style);

  icon_slot ascii_;
  icon_slot chinese_;
  icon_slot full_;
  icon_slot half_;
  icon_slot disabled_;
};
}  // namespace weasel
