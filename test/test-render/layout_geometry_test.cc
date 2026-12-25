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

class matrix_metrics final : public layout_metrics {
 public:
  explicit matrix_metrics(float scale) : scale_(scale) {}
  float dpi_scale() const noexcept override { return scale_; }
  int status_icon_size() const noexcept override { return 24; }
  SIZE measure(const std::wstring& text, text_role role) override {
    if (text.empty())
      return {};
    const int height = role == text_role::label     ? 10
                       : role == text_role::comment ? 14
                                                    : 20;
    const auto length = static_cast<int>(text.size());
    return {length * (role == text_role::label ? 5 : 9),
            height + (length > 7 ? 11 : 0)};
  }
  int minimum_column_width(text_role role) override {
    return role == text_role::comment ? 16 : 24;
  }
  text_line_metrics line_metrics(text_role role) const override {
    return role == text_role::label     ? text_line_metrics{12, 8}
           : role == text_role::comment ? text_line_metrics{16, 11}
                                        : text_line_metrics{23, 17};
  }
  font_points current_font_points() const override { return {10, 14, 12}; }
  void resize_fonts(const UIStyle&, font_points) override {}
  bool highlight_overflow(const RECT& background,
                          const RECT& highlight,
                          int,
                          int) override {
    return highlight.left < background.left ||
           highlight.right > background.right ||
           highlight.top < background.top ||
           highlight.bottom > background.bottom;
  }

 private:
  float scale_;
};

// Frozen from rabbit-ime 1b6592b, before the Rust layout migration.
// Use value-only measurements so the baseline is independent of installed
// fonts.
TEST(LayoutGeometryMigration, OriginalCandidateGeometry) {
  for (const int mode : {0, 1, 2, 3}) {
    const bool vertical = mode == 1;
    std::uint64_t digest = 14695981039346656037ULL;
    size_t cases = 0;
    for (const float scale : {1.0f, 1.25f, 1.5f, 2.0f})
      for (const auto alignment :
           {UIStyle::ALIGN_TOP, UIStyle::ALIGN_CENTER, UIStyle::ALIGN_BOTTOM})
        for (const bool automatic : {false, true})
          for (const int count : {0, 1, 6, 100})
            for (const int variant : {0, 1, 2, 3, 4, 5}) {
              UIStyle style;
              style.layout_type = mode >= 2  ? UIStyle::LAYOUT_VERTICAL_TEXT
                                  : vertical ? UIStyle::LAYOUT_VERTICAL
                                             : UIStyle::LAYOUT_HORIZONTAL;
              style.vertical_text_with_wrap = mode == 3;
              style.vertical_text_left_to_right = variant % 2 == 0;
              style.max_height = mode >= 2 && variant % 2 ? 120 : 0;
              style.align_type = alignment;
              style.linespacing = automatic ? 0 : 120;
              style.baseline = automatic ? 0 : 90;
              style.font_point = 14;
              style.label_font_point = variant == 5 ? 0 : 10;
              style.comment_font_point = variant == 4 ? 0 : 12;
              style.margin_x = 8;
              style.margin_y = 7;
              style.border = 2;
              style.shadow_radius = variant % 2 ? 5 : 0;
              style.shadow_offset_x = -2;
              style.shadow_offset_y = 3;
              style.spacing = 4;
              style.candidate_spacing = 6;
              style.hilite_spacing = 3;
              style.hilite_padding_x = 4;
              style.hilite_padding_y = 3;
              style.min_width = variant == 1 ? 200 : 0;
              style.max_width = variant % 2 ? 125 : 0;
              style.min_height = variant == 2 ? 90 : 0;
              style.inline_preedit = variant == 3;
              style.client_caps = INLINE_PREEDIT_CAPABLE;
              style.reserve_mark_space = variant % 2 == 0;
              style.vertical_right_to_left = variant == 2;
              style.comment_text_color = variant == 1 ? 0 : 0xff112233;
              style.hilited_comment_text_color = variant == 2 ? 0 : 0xff123456;
              style.hilited_mark_color = variant == 4 ? 0 : 0xff112233;
              style.prevpage_color = style.nextpage_color = 0xff112233;
              Context context;
              if (variant != 0)
                context.preedit.str = L"ni hao";
              if (variant == 4)
                context.aux.str = L"aux";
              context.preedit.attributes.emplace_back(1, 3, HIGHLIGHTED);
              for (int i = 0; i < count; ++i) {
                context.cinfo.candies.emplace_back(
                    i % 3 == 0 ? L"longer candidate" : L"\u4f60");
                context.cinfo.labels.emplace_back(std::to_wstring(i + 1));
                context.cinfo.comments.emplace_back(i % 2 ? L"comment" : L"");
              }
              context.cinfo.highlighted = count == 0 ? 0 : count / 2;
              Status status;
              status.composing = variant != 4;
              status.ascii_mode = variant == 5;
              matrix_metrics metrics(scale);
              std::unique_ptr<Layout> layout;
              if (mode >= 2)
                layout = std::make_unique<VHorizontalLayout>(style, context,
                                                             status, metrics);
              else if (vertical)
                layout = std::make_unique<VerticalLayout>(style, context,
                                                          status, metrics);
              else
                layout = std::make_unique<HorizontalLayout>(style, context,
                                                            status, metrics);
              layout->DoLayout();
              digest =
                  (digest ^ Fingerprint(*layout, count)) * 1099511628211ULL;
              ++cases;
            }
    EXPECT_EQ(cases, 576u);
    if (mode < 2)
      EXPECT_EQ(digest,
                vertical ? 8269848196181651009ULL : 4331617559501895953ULL);
    else
      EXPECT_EQ(digest,
                mode == 2 ? 13254523505288278449ULL : 12846711232033995849ULL);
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
