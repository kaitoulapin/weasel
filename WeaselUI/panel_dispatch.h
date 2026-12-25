#pragma once
#include <basetsd.h>
#include <cstddef>
#include <cstdint>
#include <memory>
#include <utility>

namespace weasel {
class WeaselPanel;
namespace panel {
enum class Event : std::uint8_t;

// The HWND does not own the C++ UI. Each message locks this weak adapter
// for its synchronous callback; the Rust host owns the adapter itself.
class PanelDispatch final {
 public:
  explicit PanelDispatch(std::weak_ptr<WeaselPanel> owner)
      : owner_(std::move(owner)) {}
  void dispatch(Event event,
                SSIZE_T hwnd,
                std::size_t wparam,
                SSIZE_T lparam) const noexcept;

 private:
  std::weak_ptr<WeaselPanel> owner_;
};
}  // namespace panel
}  // namespace weasel
