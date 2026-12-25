#pragma once

#include "layout_types.h"
#include <windows.h>
#include <WeaselIPCData.h>

#include <array>
#include <cstdint>
#include <optional>
#include <memory>
#include <vector>

namespace weasel {
// Existing layout solver; its implementation is the next migration boundary.
class Layout;  // NOLINT(readability-identifier-naming)
class layout_metrics;

// Value-only geometry. Neither the window nor the painter retains a layout
// algorithm, its borrowed input, or its mutable measurement resources.
struct candidate_geometry {
  RECT bounds{};
  RECT label{};
  RECT text{};
  RECT comment{};
  corner_rounding rounding{};
};

struct text_geometry {
  RECT bounds{};
  RECT before{};
  RECT highlighted{};
  RECT after{};
};

struct layout_result {
  SIZE size{};
  RECT content{};
  RECT highlight{};
  RECT status_icon{};
  RECT previous_page{};
  RECT next_page{};
  text_geometry preedit{};
  text_geometry auxiliary{};
  TextRange preedit_range{};
  corner_rounding text_rounding{};
  std::vector<candidate_geometry> candidates;
  int offset_x{};
  int offset_y{};
  int mark_width{};
  int mark_height{};
  int mark_gap{};
  bool inline_preedit{};
  bool show_status_icon{};
};

[[nodiscard]] layout_result capture_layout(Layout& layout, std::size_t count);

// The native adapter publishes one coherent revision, shared by drawing and
// hit testing. No HWND, COM object or callback is part of the frame.
struct candidate_frame {
  Context context;
  Status status;
  UIStyle style;
  layout_result layout;
  std::uint64_t revision{};
  bool hidden{};
  float dpi_scale{1.0f};

  [[nodiscard]] int count() const noexcept {
    return static_cast<int>(layout.candidates.size());
  }
};

[[nodiscard]] std::optional<candidate_frame> build_candidate_frame(
    Context context,
    Status status,
    UIStyle style,
    bool in_server,
    const RECT& work_area,
    layout_metrics& metrics,
    std::uint64_t revision);

struct frame_offsets {
  std::array<int, max_candidate_count> candidates{};
  int preedit{};
  int auxiliary{};
};

// Positioning transforms use precisely the same rectangles for drawing and
// for interaction, even before the next WM_PAINT.
[[nodiscard]] frame_offsets calculate_offsets(const candidate_frame& frame,
                                              float dpi_scale,
                                              bool reversed);
[[nodiscard]] RECT candidate_hit_rect(const candidate_frame& frame,
                                      const frame_offsets& offsets,
                                      float dpi_scale,
                                      int index);

// Highlight changes legitimately create a new frame between mouse-down and
// mouse-up. Only the same input, page, and candidate list may be committed.
[[nodiscard]] bool same_candidate_page(const candidate_frame& first,
                                       const candidate_frame& second);
// A newer revision can safely accept a pointer event from the most recently
// presented frame only when its page and interactive rectangles are unchanged.
[[nodiscard]] bool same_hit_geometry(const candidate_frame& first,
                                     const candidate_frame& second);

enum class candidate_action {
  none,
  select,
  highlight,
  previous_page,
  next_page,
  scroll_up,
  scroll_down
};

struct candidate_event {
  std::uint64_t revision{};
  candidate_action action{candidate_action::none};
  std::size_t index{};
};

[[nodiscard]] bool accepts_event(const candidate_frame& frame,
                                 const candidate_event& event) noexcept;
}  // namespace weasel
