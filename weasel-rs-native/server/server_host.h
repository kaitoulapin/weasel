#pragma once
#include <memory>
#include <cstdint>
#include <rust/cxx.h>

namespace weasel::desktop {
struct desktop_state;

// Only the Windows window/renderer adapter remains native.
class native_host {
 public:
  native_host();
  ~native_host();
  native_host(const native_host&) = delete;
  native_host& operator=(const native_host&) = delete;
  native_host(native_host&&) = delete;
  native_host& operator=(native_host&&) = delete;

  rust::isize start_window();
  void initialize_renderer();
  bool tray_visible() const noexcept;
  std::uint8_t independent_render_mode() const noexcept;
  std::uint8_t renderer_priority() const noexcept;
  std::int32_t run(const desktop_state& desktop);
  void shutdown();

 private:
  struct implementation;
  std::unique_ptr<implementation> impl_;
};

std::unique_ptr<native_host> create_native_host();
}  // namespace weasel::desktop
