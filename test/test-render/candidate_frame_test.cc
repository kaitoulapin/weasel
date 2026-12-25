#include "../../WeaselUI/candidate_frame.h"
#include "../../WeaselUI/WeaselPanel.h"
#include "../../WeaselUI/layout_metrics.h"
#include <WeaselUI.h>
#include <gtest/gtest.h>
#include <wil/resource.h>

namespace {
using namespace weasel;

candidate_frame fixture() {
  candidate_frame frame;
  frame.revision = 7;
  frame.context.preedit.str = L"abc";
  frame.status.schema_id = L"fixture";
  frame.status.composing = true;
  frame.context.cinfo.candies = {Text(L"one"), Text(L"two")};
  frame.context.cinfo.labels = {Text(L"1"), Text(L"2")};
  frame.context.cinfo.comments = {Text(), Text()};
  frame.style.spacing = 4;
  frame.style.candidate_spacing = 3;
  frame.style.hilite_padding_x = 2;
  frame.style.hilite_padding_y = 1;
  frame.layout.preedit.bounds = {10, 5, 60, 15};
  frame.layout.candidates = {candidate_geometry{.bounds = {10, 19, 60, 29}},
                             candidate_geometry{.bounds = {10, 32, 60, 42}}};
  return frame;
}

TEST(CandidateFrame, RevisionAndPageValidation) {
  const auto first = fixture();
  EXPECT_FALSE(accepts_event(first, {first.revision, candidate_action::none}));
  EXPECT_TRUE(accepts_event(first, {7, candidate_action::select, 0}));
  EXPECT_FALSE(accepts_event(first, {6, candidate_action::select, 0}));
  EXPECT_FALSE(accepts_event(first, {7, candidate_action::highlight, 2}));
  EXPECT_FALSE(accepts_event(first, {7, candidate_action::previous_page}));
  EXPECT_TRUE(accepts_event(first, {7, candidate_action::next_page}));
  auto next = first;
  ++next.revision;
  next.context.cinfo.highlighted = 1;
  EXPECT_TRUE(same_candidate_page(first, next));
  EXPECT_TRUE(same_hit_geometry(first, next));
  next.layout.candidates.at(1).bounds.right++;
  EXPECT_FALSE(same_hit_geometry(first, next));
  next.layout = first.layout;
  EXPECT_FALSE(accepts_event(next, {7, candidate_action::select, 1}));
  EXPECT_TRUE(accepts_event(next, {8, candidate_action::select, 1}));
  next.context.cinfo.candies[1].str = L"changed";
  EXPECT_FALSE(same_candidate_page(first, next));
  next = first;
  next.context.cinfo.currentPage++;
  EXPECT_FALSE(same_candidate_page(first, next));
  next = first;
  next.status.schema_id = L"another";
  EXPECT_FALSE(same_candidate_page(first, next));
  next = first;
  next.hidden = true;
  EXPECT_FALSE(accepts_event(next, {7, candidate_action::select, 0}));
}

TEST(CandidateFrame, ReversePlacementAndHitTestUseSameGeometry) {
  const auto frame = fixture();
  const auto regular = calculate_offsets(frame, 1, false);
  const auto normal = candidate_hit_rect(frame, regular, 1, 0);
  const RECT expected_normal{8, 18, 62, 30};
  EXPECT_TRUE(EqualRect(&normal, &expected_normal));
  const auto reverse = calculate_offsets(frame, 1, true);
  EXPECT_EQ(reverse.preedit, 27);
  EXPECT_EQ(reverse.auxiliary, 0);
  EXPECT_EQ(reverse.candidates.at(0), -1);
  EXPECT_EQ(reverse.candidates.at(1), -27);
  const auto first = candidate_hit_rect(frame, reverse, 1, 0);
  const auto second = candidate_hit_rect(frame, reverse, 1, 1);
  const RECT expected_first{8, 17, 62, 29};
  const RECT expected_second{8, 4, 62, 16};
  EXPECT_TRUE(EqualRect(&first, &expected_first));
  EXPECT_TRUE(EqualRect(&second, &expected_second));
  const auto invalid = candidate_hit_rect(frame, reverse, 1, -1);
  EXPECT_TRUE(IsRectEmpty(&invalid));
  auto empty = frame;
  empty.layout.candidates.clear();
  EXPECT_EQ(calculate_offsets(empty, 1, true).preedit, 0);
}

TEST(CandidateFrame, WindowRejectsReleaseAfterCandidateReplacement) {
  const auto com = wil::CoInitializeEx(COINIT_APARTMENTTHREADED);
  UI ui;
  auto& style = ui.style();
  style.layout_type = UIStyle::LAYOUT_VERTICAL;
  style.font_face = L"Segoe UI";
  style.font_point = 14;
  style.margin_x = style.margin_y = 8;
  style.hilite_padding_x = style.hilite_padding_y = 3;
  style.hilited_candidate_back_color = 0xff225599;
  style.hover_type = UIStyle::NONE;
  Context input;
  input.cinfo.candies.emplace_back(L"candidate");
  input.cinfo.labels.emplace_back(L"1");
  input.cinfo.comments.emplace_back();
  Status status;
  status.composing = true;
  status.schema_id = L"fixture";
  int selections = 0;
  ui.SetUICallBack([&](size_t* selection, size_t*, bool*, bool*) {
    if (selection) {
      EXPECT_EQ(*selection, 0u);
      ++selections;
    }
  });
  ui.ctx() = input;
  ui.status() = status;
  auto model = std::make_shared<ui_model>();
  model->context = ui.ctx();
  model->status = ui.status();
  model->style = ui.style();
  model->callback = ui.uiCallback();
  auto panel = std::make_shared<WeaselPanel>(model);
  ASSERT_TRUE(panel->Create(nullptr));
  panel->Refresh();
  SendMessageW(panel->hwnd(), WM_PAINT, 0, 0);
  // Hidden, synthetic UI only; no input is sent into other applications.
  const auto frame = panel->current_frame();
  ASSERT_TRUE(frame);
  ASSERT_EQ(frame->count(), 1);
  const auto click_point = [&]() {
    const auto offsets =
        calculate_offsets(*frame, frame->dpi_scale, panel->GetIsReposition());
    const auto rect = candidate_hit_rect(*frame, offsets, frame->dpi_scale, 0);
    EXPECT_FALSE(IsRectEmpty(&rect));
    return MAKELPARAM((rect.left + rect.right) / 2,
                      (rect.top + rect.bottom) / 2);
  };
  const auto point = click_point();
  SendMessageW(panel->hwnd(), WM_LBUTTONDOWN, MK_LBUTTON, point);
  SendMessageW(panel->hwnd(), WM_LBUTTONUP, 0, point);
  ASSERT_EQ(selections, 1);
  SendMessageW(panel->hwnd(), WM_LBUTTONDOWN, MK_LBUTTON, point);
  panel->Refresh();  // Same semantic page, new frame.
  SendMessageW(panel->hwnd(), WM_LBUTTONUP, 0, point);
  ASSERT_EQ(selections, 2);
  SendMessageW(panel->hwnd(), WM_LBUTTONDOWN, MK_LBUTTON, point);
  input.cinfo.candies.at(0).str = L"replacement";
  model->context = input;
  panel->Refresh();
  SendMessageW(panel->hwnd(), WM_LBUTTONUP, 0, point);
  EXPECT_EQ(selections, 2);
  // A new page has been computed but not painted yet: a press is ignored too.
  SendMessageW(panel->hwnd(), WM_LBUTTONDOWN, MK_LBUTTON, point);
  SendMessageW(panel->hwnd(), WM_LBUTTONUP, 0, point);
  EXPECT_EQ(selections, 2);
  panel->DestroyWindow();
}
TEST(CandidateFrame, CallbackMayReleaseLastExternalPanelOwner) {
  const auto com = wil::CoInitializeEx(COINIT_APARTMENTTHREADED);
  auto model = std::make_shared<ui_model>();
  model->style.font_face = L"Segoe UI";
  model->style.font_point = 14;
  model->style.margin_x = model->style.margin_y = 8;
  model->context.cinfo.candies.emplace_back(L"candidate");
  model->context.cinfo.labels.emplace_back(L"1");
  model->context.cinfo.comments.emplace_back();
  model->status.composing = true;
  auto panel = std::make_shared<WeaselPanel>(model);
  ASSERT_TRUE(panel->Create(nullptr));
  panel->Refresh();
  SendMessageW(panel->hwnd(), WM_PAINT, 0, 0);
  const auto frame = panel->current_frame();
  ASSERT_TRUE(frame);
  const auto hwnd = panel->hwnd();
  std::weak_ptr<WeaselPanel> observed = panel;
  bool selected = false;
  model->callback = [&](size_t* selection, size_t*, bool*, bool*) {
    if (!selection)
      return;
    selected = true;
    panel->DestroyWindow();
    panel->ReleaseAllResources();
    panel.reset();
    EXPECT_FALSE(observed.expired());
  };
  const auto offsets =
      calculate_offsets(*frame, frame->dpi_scale, panel->GetIsReposition());
  const auto rect = candidate_hit_rect(*frame, offsets, frame->dpi_scale, 0);
  const auto point =
      MAKELPARAM((rect.left + rect.right) / 2, (rect.top + rect.bottom) / 2);
  SendMessageW(hwnd, WM_LBUTTONDOWN, MK_LBUTTON, point);
  SendMessageW(hwnd, WM_LBUTTONUP, 0, point);
  EXPECT_TRUE(selected);
  EXPECT_TRUE(observed.expired());
  EXPECT_FALSE(IsWindow(hwnd));
}

class fake_metrics final : public layout_metrics {
 public:
  float dpi_scale() const noexcept override { return 1.0f; }
  int status_icon_size() const noexcept override { return 32; }
  SIZE measure(const std::wstring& text, text_role) override {
    if (text.empty())
      return {};
    return {static_cast<LONG>(text.size()) * 8, 16};
  }
  int minimum_column_width(text_role) override { return 8; }
  text_line_metrics line_metrics(text_role) const override { return {16, 12}; }
  font_points current_font_points() const override { return {10, 14, 12}; }
  void resize_fonts(const UIStyle&, font_points) override {}
  bool highlight_overflow(const RECT&, const RECT&, int, int) override {
    return false;
  }
};

TEST(CandidateFrame, LayoutFactoryNeedsOnlyMeasuredValues) {
  auto input = fixture();
  auto& style = input.style;
  style.font_point = style.label_font_point = style.comment_font_point = 12;
  style.margin_x = 6;
  style.margin_y = 6;
  fake_metrics metrics;
  for (const auto type : {UIStyle::LAYOUT_VERTICAL, UIStyle::LAYOUT_HORIZONTAL,
                          UIStyle::LAYOUT_VERTICAL_TEXT}) {
    style.layout_type = type;
    const auto result = build_candidate_frame(input.context, input.status,
                                              style, false, {}, metrics, 9);
    ASSERT_TRUE(result);
    EXPECT_EQ(result->revision, 9u);
    EXPECT_EQ(result->count(), 2);
    EXPECT_GT(result->layout.size.cx, 0);
    EXPECT_GT(result->layout.size.cy, 0);
  }
}
}  // namespace
