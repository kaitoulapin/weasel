#pragma once

#include <windows.h>
#include <cstdint>
#include <memory>
#include <rust/cxx.h>

namespace weasel::native_preview {
struct change;
struct pick_result;

// Owns the editor subclass, COM apartment and real candidate renderer.
// All calls and destruction stay on the creating UI thread.
class preview_owner {
 public:
  explicit preview_owner(HWND editor);
  ~preview_owner();
  preview_owner(const preview_owner&) = delete;
  preview_owner& operator=(const preview_owner&) = delete;
  bool update(rust::Str yaml,
              rust::Str preset,
              rust::Slice<const change> changes,
              bool global_style,
              rust::Slice<std::uint32_t> colors) noexcept;

 private:
  class implementation;
  std::unique_ptr<implementation> impl_;
  friend std::unique_ptr<preview_owner> create_preview(
      std::intptr_t editor,
      std::intptr_t owner) noexcept;
};

bool on_ui_thread(std::intptr_t window) noexcept;
std::unique_ptr<preview_owner> create_preview(std::intptr_t editor,
                                              std::intptr_t owner) noexcept;
pick_result pick_color() noexcept;
}  // namespace weasel::native_preview
