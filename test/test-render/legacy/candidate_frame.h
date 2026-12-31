#pragma once

#include "layout_types.h"
#include "weasel_layout_bridge.h"
#include <windows.h>
#include <WeaselIPCData.h>

#include <array>
#include <cstdint>
#include <optional>
#include <memory>
#include <vector>
#include <utility>

namespace weasel {
// Native solver adapter: geometry policies are supplied by the Rust core.
class layout_metrics;
layout_data::FrameContent project_frame_content(const ipc_context& context);
layout_data::FrameStatus project_frame_status(const ipc_status& status);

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
  text_range preedit_range{};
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

[[nodiscard]] layout_result project_native_layout(
    const layout_data::FrameLayout& layout);

// The native adapter publishes one coherent revision, shared by drawing and
// hit testing. No HWND, COM object or callback is part of the frame.
struct frame_projection {
  ipc_context context;
  ipc_status status;
  ui_style style;
  layout_result layout;
  std::uint64_t revision{};
  bool hidden{};
  float dpi_scale{1.0f};

  [[nodiscard]] int count() const noexcept {
    return static_cast<int>(layout.candidates.size());
  }
};

// Rust owns the immutable frame and its hit geometry. This native projection
// is retained only while the old D2D renderer and HWND host consume it.
class candidate_frame final {
 public:
  explicit candidate_frame(frame_projection projection,
                           bool in_server = false,
                           const candidate_frame* previous = nullptr);
  candidate_frame(frame_projection projection,
                  rust::Box<layout_data::CandidateFrame> model)
      : native_(std::move(projection)), model_(std::move(model)) {}
  [[nodiscard]] const frame_projection& native() const noexcept {
    return native_;
  }
  [[nodiscard]] const layout_data::CandidateFrame& model() const noexcept {
    return *model_;
  }
  [[nodiscard]] int count() const noexcept { return native_.count(); }

 private:
  frame_projection native_;
  rust::Box<layout_data::CandidateFrame> model_;
};

[[nodiscard]] std::optional<candidate_frame> build_candidate_frame(
    ipc_context context,
    ipc_status status,
    ui_style style,
    bool in_server,
    const RECT& work_area,
    layout_metrics& metrics,
    std::uint64_t revision,
    const candidate_frame* previous = nullptr);

class TipDevice;
[[nodiscard]] std::optional<candidate_frame> build_tip_frame(
    ipc_context context,
    ipc_status status,
    ui_style style,
    bool in_server,
    const RECT& work_area,
    TipDevice& device,
    std::uint64_t revision,
    const candidate_frame* previous = nullptr);

[[nodiscard]] RECT candidate_hit_rect(
    const layout_data::FramePresentation& presentation,
    int index) noexcept;

using candidate_action = layout_data::CandidateAction;
using candidate_event = layout_data::CandidateEvent;
}  // namespace weasel
