#pragma once
#include <windows.h>

namespace weasel {

// Use the SDK's RECT, SIZE and POINT directly. These helpers preserve the
// former ATL geometry semantics without requiring any wrapper types.
constexpr int RectWidth(const RECT& rect) noexcept {
  return rect.right - rect.left;
}
constexpr int RectHeight(const RECT& rect) noexcept {
  return rect.bottom - rect.top;
}
constexpr bool RectIsNull(const RECT& rect) noexcept {
  return rect.left == 0 && rect.top == 0 && rect.right == 0 && rect.bottom == 0;
}
constexpr bool PointsEqual(const POINT& lhs, const POINT& rhs) noexcept {
  return lhs.x == rhs.x && lhs.y == rhs.y;
}
inline void DeflateRect(RECT& rect, int x, int y) noexcept {
  ::InflateRect(&rect, -x, -y);
}
constexpr void SetSize(SIZE& size, int x, int y) noexcept {
  size.cx = x;
  size.cy = y;
}

}  // namespace weasel
