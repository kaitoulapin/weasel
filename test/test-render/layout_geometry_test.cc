#include <windows.h>
#include <wil/resource.h>
#include "../../WeaselUI/FullScreenLayout.h"
#include "../../WeaselUI/candidate_frame.h"
#include "../../WeaselUI/d2d_layout_metrics.h"
#include "../../WeaselUI/HorizontalLayout.h"
#include "../../WeaselUI/VerticalLayout.h"
#include "../../WeaselUI/VHorizontalLayout.h"
#include <gtest/gtest.h>

import std;

namespace {
using namespace weasel;

static_assert(std::has_virtual_destructor_v<Layout>);

std::uint64_t Fingerprint(Layout& layout, int count) {
  std::uint64_t hash = 14695981039346656037ULL;
  auto add = [&](LONG item) {
    hash = (hash ^ static_cast<std::uint32_t>(item)) * 1099511628211ULL;
  };
  auto rect = [&](const RECT& r) {
    add(r.left);
    add(r.top);
    add(r.right);
    add(r.bottom);
  };
  auto rounding = [&](const corner_rounding& r) {
    add(r.top_left);
    add(r.top_right);
    add(r.bottom_left);
    add(r.bottom_right);
    add(r.hemispherical);
  };
  add(layout.GetContentSize().cx);
  add(layout.GetContentSize().cy);
  rect(layout.GetContentRect());
  rect(layout.GetPreeditRect());
  rect(layout.GetAuxiliaryRect());
  rect(layout.GetHighlightRect());
  rect(layout.GetStatusIconRect());
  rect(layout.GetPrepageRect());
  rect(layout.GetNextpageRect());
  rect(layout.GetPreeditBeforeRect());
  rect(layout.GetPreeditHiliteRect());
  rect(layout.GetPreeditAfterRect());
  rect(layout.GetAuxBeforeRect());
  rect(layout.GetAuxHiliteRect());
  rect(layout.GetAuxAfterRect());
  rounding(layout.GetTextRoundInfo());
  for (int i = 0; i < count; ++i) {
    rect(layout.GetCandidateRect(i));
    rect(layout.GetCandidateLabelRect(i));
    rect(layout.GetCandidateTextRect(i));
    rect(layout.GetCandidateCommentRect(i));
    rounding(layout.GetRoundInfo(i));
  }
  add(layout.mark_width);
  add(layout.mark_height);
  add(layout.mark_gap);
  return hash;
}
void ExpectSnapshotMatches(Layout& solver,
                           const layout_result& result,
                           int count) {
  const auto equals = [](const RECT& a, const RECT& b) {
    EXPECT_TRUE(EqualRect(&a, &b));
  };
  const auto rounding = [](const corner_rounding& a, const corner_rounding& b) {
    EXPECT_EQ(a.top_left, b.top_left);
    EXPECT_EQ(a.top_right, b.top_right);
    EXPECT_EQ(a.bottom_left, b.bottom_left);
    EXPECT_EQ(a.bottom_right, b.bottom_right);
    EXPECT_EQ(a.hemispherical, b.hemispherical);
  };
  EXPECT_EQ(result.size.cx, solver.GetContentSize().cx);
  EXPECT_EQ(result.size.cy, solver.GetContentSize().cy);
  equals(result.content, solver.GetContentRect());
  equals(result.highlight, solver.GetHighlightRect());
  equals(result.status_icon, solver.GetStatusIconRect());
  equals(result.previous_page, solver.GetPrepageRect());
  equals(result.next_page, solver.GetNextpageRect());
  equals(result.preedit.bounds, solver.GetPreeditRect());
  equals(result.preedit.before, solver.GetPreeditBeforeRect());
  equals(result.preedit.highlighted, solver.GetPreeditHiliteRect());
  equals(result.preedit.after, solver.GetPreeditAfterRect());
  equals(result.auxiliary.bounds, solver.GetAuxiliaryRect());
  equals(result.auxiliary.before, solver.GetAuxBeforeRect());
  equals(result.auxiliary.highlighted, solver.GetAuxHiliteRect());
  equals(result.auxiliary.after, solver.GetAuxAfterRect());
  EXPECT_TRUE(result.preedit_range == solver.GetPreeditRange());
  rounding(result.text_rounding, solver.GetTextRoundInfo());
  EXPECT_EQ(result.offset_x, solver.offsetX);
  EXPECT_EQ(result.offset_y, solver.offsetY);
  EXPECT_EQ(result.mark_width, solver.mark_width);
  EXPECT_EQ(result.mark_height, solver.mark_height);
  EXPECT_EQ(result.mark_gap, solver.mark_gap);
  EXPECT_EQ(result.inline_preedit, solver.IsInlinePreedit());
  EXPECT_EQ(result.show_status_icon, solver.ShouldDisplayStatusIcon());
  ASSERT_EQ(result.candidates.size(), static_cast<std::size_t>(count));
  for (int i = 0; i < count; ++i) {
    const auto& candidate = result.candidates.at(static_cast<std::size_t>(i));
    equals(candidate.bounds, solver.GetCandidateRect(i));
    equals(candidate.label, solver.GetCandidateLabelRect(i));
    equals(candidate.text, solver.GetCandidateTextRect(i));
    equals(candidate.comment, solver.GetCandidateCommentRect(i));
    rounding(candidate.rounding, solver.GetRoundInfo(i));
  }
}

void RunGeometryFixture(int variant) {
  Context context;
  context.preedit.str = L"ni hao";
  context.preedit.attributes.emplace_back(1, 3, HIGHLIGHTED);
  context.aux.str = L"aux text";
  for (int i = 0; i < 5; ++i) {
    context.cinfo.candies.emplace_back(i % 2 ? L"longer candidate"
                                             : L"\u4f60\u597d");
    context.cinfo.labels.emplace_back(std::to_wstring(i + 1));
    context.cinfo.comments.emplace_back(i % 2 ? L"comment" : L"");
  }
  context.cinfo.highlighted = 2;
  Status status;
  status.composing = true;
  // All normal, wrapped, and fullscreen layouts share the same fixture.
  UIStyle style;
  style.layout_type =
      static_cast<UIStyle::LayoutType>(variant == 6 ? 2 : variant);
  style.vertical_text_with_wrap = variant == 6;
  style.vertical_text_left_to_right = true;
  style.font_face = style.label_font_face = style.comment_font_face =
      L"Segoe UI";
  style.font_point = 14;
  style.label_font_point = 10;
  style.comment_font_point = 12;
  style.margin_x = 8;
  style.margin_y = 9;
  style.border = 1;
  style.spacing = 5;
  style.candidate_spacing = 7;
  style.hilite_spacing = 4;
  style.hilite_padding_x = 3;
  style.hilite_padding_y = 2;
  style.round_corner = 4;
  style.round_corner_ex = 6;
  style.shadow_radius = 4;
  style.shadow_offset_x = -2;
  style.shadow_offset_y = 3;
  style.prevpage_color = style.nextpage_color = style.hilited_mark_color =
      0xff112233;
  style.reserve_mark_space = true;
  style.mark_text = L"|";
  if (variant == 6)
    style.max_height = 110;
  auto device = std::make_shared<D2D>(style);
  device->InitDirectWriteResources();
  ASSERT_TRUE(device->pTextFormat);
  d2d_layout_metrics metrics(*device);
  const auto make_layout = [&]() -> std::unique_ptr<Layout> {
    switch (style.layout_type) {
      case UIStyle::LAYOUT_VERTICAL:
      case UIStyle::LAYOUT_VERTICAL_FULLSCREEN:
        return std::make_unique<VerticalLayout>(style, context, status,
                                                metrics);
      case UIStyle::LAYOUT_HORIZONTAL:
      case UIStyle::LAYOUT_HORIZONTAL_FULLSCREEN:
        return std::make_unique<HorizontalLayout>(style, context, status,
                                                  metrics);
      default:
        return std::make_unique<VHorizontalLayout>(style, context, status,
                                                   metrics);
    }
  };
  const RECT position{100, 100, 120, 120};
  auto layout = make_layout();
  if (variant >= 3 && variant <= 5)
    layout = std::make_unique<FullScreenLayout>(style, context, status,
                                                monitor_work_area(position),
                                                std::move(layout), metrics);
  layout->DoLayout();
  ASSERT_GT(layout->GetContentSize().cx, 0);
  ASSERT_GT(layout->GetContentSize().cy, 0);
  const auto fingerprint = Fingerprint(*layout, 5);
  ExpectSnapshotMatches(*layout, capture_layout(*layout, 5), 5);
  std::cout << "geometry " << variant << " " << fingerprint << '\n';
  if (variant < 3 || variant == 6) {
    constexpr int repeats = 100;
    const auto start = std::chrono::steady_clock::now();
    for (int i = 0; i < repeats; ++i) {
      auto fresh = make_layout();
      fresh->DoLayout();
      ASSERT_EQ(Fingerprint(*fresh, 5), fingerprint);
      const auto geometry = capture_layout(*fresh, 5);
      EXPECT_EQ(geometry.size.cx, fresh->GetContentSize().cx);
      EXPECT_EQ(geometry.size.cy, fresh->GetContentSize().cy);
    }
    const auto elapsed = std::chrono::duration<double, std::micro>(
        std::chrono::steady_clock::now() - start);
    std::cout << "layout-us " << variant << " " << elapsed.count() / repeats
              << '\n';
  }
}

class LayoutGeometry : public testing::TestWithParam<int> {};

TEST_P(LayoutGeometry, Stable) {
  const auto com = wil::CoInitializeEx(COINIT_APARTMENTTHREADED);
  {
    // Drain graphics objects before the apartment and DXGI process detach.
    const auto cleanup = wil::scope_exit([] {
      D2D::ReleaseDeferred();
      DeviceResources::Get().Reset();
    });
    RunGeometryFixture(GetParam());
  }
  const auto& resources = DeviceResources::Get();
  EXPECT_FALSE(resources.direct3dDevice);
  EXPECT_FALSE(resources.dxgiDevice);
  EXPECT_FALSE(resources.dxFactory);
  EXPECT_FALSE(resources.d2Factory);
  EXPECT_FALSE(resources.d2Device);
  EXPECT_FALSE(resources.dcompDevice);
  EXPECT_FALSE(resources.m_pWriteFactory);
  EXPECT_FALSE(resources.wicFactory);
}

INSTANTIATE_TEST_SUITE_P(AllLayouts, LayoutGeometry, testing::Range(0, 7));
}  // namespace
