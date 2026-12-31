#pragma once
namespace weasel {
bool is_loader_lock_held();
namespace graphics {
bool loader_lock_held() noexcept;
}
}  // namespace weasel
