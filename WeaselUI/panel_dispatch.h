#pragma once
#include <basetsd.h>
#include <cstddef>
#include <cstdint>
#include <memory>
#include <utility>

namespace weasel {
struct ui_model;
class WeaselPanel;
namespace layout_data {
enum class CandidateAction : std::uint8_t;
}
namespace panel {

// Native callback adapter holds no window or renderer resources.
class PanelDispatch final {
 public:
  explicit PanelDispatch(std::weak_ptr<ui_model> model)
      : model_(std::move(model)) {}
  void bind(std::weak_ptr<WeaselPanel> owner) { owner_ = std::move(owner); }
  bool action(layout_data::CandidateAction action,
              std::size_t index) const noexcept;
  bool composing() const noexcept;

 private:
  std::weak_ptr<ui_model> model_;
  std::weak_ptr<WeaselPanel> owner_;
};
}  // namespace panel
}  // namespace weasel
