#pragma once

#include "candidate_frame.h"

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
                          float bar_scale,
                          int highlighted_override = -1);
};
}  // namespace weasel
