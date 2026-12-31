#include "loader_lock.h"
#include <windows.h>
#include <winternl.h>

namespace weasel {
bool is_loader_lock_held() {
  using is_locked_fn = BOOLEAN(NTAPI*)(PRTL_CRITICAL_SECTION);
  // GetProcAddress exposes FARPROC; the call needs the exact NTAPI signature.
  static const auto is_locked =
      // NOLINTNEXTLINE(cppcoreguidelines-pro-type-reinterpret-cast)
      reinterpret_cast<is_locked_fn>(
          GetProcAddress(GetModuleHandleW(L"ntdll.dll"),
                         "RtlIsCriticalSectionLockedByThread"));
  if (!is_locked)
    return true;
  // PEB::LoaderLock is not exposed by the SDK; these offsets match the
  // Windows x86 and 64-bit (x64/ARM64) PEB layouts checked by DXGI.
#ifdef _WIN64
  constexpr size_t loader_lock_offset = 0x110;
#else
  constexpr size_t loader_lock_offset = 0xa0;
#endif
  const auto peb =
      // NOLINTNEXTLINE(cppcoreguidelines-pro-type-reinterpret-cast)
      reinterpret_cast<const BYTE*>(NtCurrentTeb()->ProcessEnvironmentBlock);
  // The SDK has no typed LoaderLock member; preserve the checked PEB layout.
  const auto lock =
      // NOLINTNEXTLINE(cppcoreguidelines-pro-type-reinterpret-cast,cppcoreguidelines-pro-bounds-pointer-arithmetic)
      *reinterpret_cast<PRTL_CRITICAL_SECTION const*>(peb + loader_lock_offset);
  return !lock || is_locked(lock);
}

namespace graphics {
bool loader_lock_held() noexcept {
  return is_loader_lock_held();
}
}  // namespace graphics
}  // namespace weasel
