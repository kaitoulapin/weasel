#pragma once
namespace weasel {
bool IsLoaderLockHeld();
namespace graphics {
bool loader_lock_held() noexcept;
}
}  // namespace weasel
