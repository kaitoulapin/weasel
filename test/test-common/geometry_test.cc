#include <windows.h>
#include <gtest/gtest.h>

import weasel.geometry;

namespace {
using namespace weasel;

static_assert(rect_width(RECT{4, 7, 14, 27}) == 10);
static_assert(rect_height(RECT{4, 7, 14, 27}) == 20);
static_assert(rect_is_null(RECT{}));
static_assert(!rect_is_null(RECT{4, 7, 4, 7}));
static_assert(points_equal(POINT{2, 3}, POINT{2, 3}));
static_assert(!points_equal(POINT{2, 3}, POINT{3, 2}));

TEST(Geometry, InflateAndDeflateRetainWin32Semantics) {
  RECT rect{4, 7, 14, 27};
  deflate_rect(rect, 2, 3);
  const RECT expected{6, 10, 12, 24};
  EXPECT_TRUE(EqualRect(&rect, &expected));
  deflate_rect(rect, -2, -3);
  const RECT original{4, 7, 14, 27};
  EXPECT_TRUE(EqualRect(&rect, &original));
  SIZE size{};
  set_size(size, 10, 20);
  EXPECT_EQ(size.cx, 10);
  EXPECT_EQ(size.cy, 20);
}
}  // namespace
