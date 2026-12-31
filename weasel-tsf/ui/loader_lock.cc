#include "loader_lock.h"
#include <windows.h>
#include <winternl.h>

namespace weasel {
bool IsLoaderLockHeld() {
  using IsLockedFunc = BOOLEAN(NTAPI*)(PRTL_CRITICAL_SECTION);
  static const auto isLocked = reinterpret_cast<IsLockedFunc>(GetProcAddress(
      GetModuleHandleW(L"ntdll.dll"), "RtlIsCriticalSectionLockedByThread"));
  if (!isLocked)
    return true;
  // PEB::LoaderLock is not exposed by the SDK; these offsets match the
  // Windows x86 and 64-bit (x64/ARM64) PEB layouts checked by DXGI.
#ifdef _WIN64
  constexpr size_t loaderLockOffset = 0x110;
#else
  constexpr size_t loaderLockOffset = 0xa0;
#endif
  const auto peb =
      reinterpret_cast<const BYTE*>(NtCurrentTeb()->ProcessEnvironmentBlock);
  const auto lock =
      *reinterpret_cast<PRTL_CRITICAL_SECTION const*>(peb + loaderLockOffset);
  return !lock || isLocked(lock);
}

namespace graphics {
bool loader_lock_held() noexcept {
  return IsLoaderLockHeld();
}
}  // namespace graphics
}  // namespace weasel
