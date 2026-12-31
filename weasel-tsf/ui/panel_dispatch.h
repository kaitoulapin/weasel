#pragma once
#include <basetsd.h>
#include <cstddef>
#include <cstdint>
#include <memory>
#include <utility>

namespace weasel {
struct ui_model;
class weasel_panel;
namespace layout_data {
// Forward declaration must match the CXX-generated Rust enum exactly.
// NOLINTNEXTLINE(readability-identifier-naming)
enum class CandidateAction : std::uint8_t;
}  // namespace layout_data
namespace panel {

// Native callback adapter holds no window or renderer resources.
class panel_dispatch final {
 public:
  explicit panel_dispatch(std::weak_ptr<ui_model> model)
      : model_(std::move(model)) {}
  void bind(std::weak_ptr<weasel_panel> owner) { owner_ = std::move(owner); }
  bool action(layout_data::CandidateAction action,
              std::size_t index) const noexcept;
  bool composing() const noexcept;

 private:
  std::weak_ptr<ui_model> model_;
  std::weak_ptr<weasel_panel> owner_;
};
}  // namespace panel
}  // namespace weasel
