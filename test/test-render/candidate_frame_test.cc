#include "legacy/candidate_frame.h"
#include "weasel_graphics_bridge.h"
#include "../../weasel-tsf/ui/weasel_panel.h"
#include "legacy/layout_metrics.h"
#include <ipc/model.h>
#include <array>
#include <cwchar>
#include <string_view>
#include <gtest/gtest.h>
#include <wil/resource.h>
import weasel.tsf.ui;

namespace {
using namespace weasel;

frame_projection fixture() {
  frame_projection frame;
  frame.revision = 7;
  frame.context.preedit.str = L"abc";
  frame.status.schema_id = L"fixture";
  frame.status.composing = true;
  frame.context.cinfo.candies = {ipc_text(L"one"), ipc_text(L"two")};
  frame.context.cinfo.labels = {ipc_text(L"1"), ipc_text(L"2")};
  frame.context.cinfo.comments = {ipc_text(), ipc_text()};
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
  const auto source = fixture();
  const candidate_frame first(source);
  EXPECT_FALSE(first.model().accepts_event(
      {source.revision, candidate_action::None, 0}));
  EXPECT_TRUE(first.model().accepts_event({7, candidate_action::Select, 0}));
  EXPECT_FALSE(first.model().accepts_event({6, candidate_action::Select, 0}));
  EXPECT_FALSE(
      first.model().accepts_event({7, candidate_action::Highlight, 2}));
  EXPECT_FALSE(
      first.model().accepts_event({7, candidate_action::PreviousPage, 0}));
  EXPECT_TRUE(first.model().accepts_event({7, candidate_action::NextPage, 0}));

  auto next = source;
  ++next.revision;
  next.context.cinfo.highlighted = 1;
  const candidate_frame highlighted(next);
  EXPECT_TRUE(first.model().same_candidate_page(highlighted.model()));
  EXPECT_TRUE(first.model().same_hit_geometry(highlighted.model()));
  next.layout.candidates.at(1).bounds.right++;
  EXPECT_FALSE(first.model().same_hit_geometry(candidate_frame(next).model()));
  next.layout = source.layout;
  EXPECT_FALSE(
      highlighted.model().accepts_event({7, candidate_action::Select, 1}));
  EXPECT_TRUE(
      highlighted.model().accepts_event({8, candidate_action::Select, 1}));
  next.context.cinfo.candies[1].str = L"changed";
  EXPECT_FALSE(
      first.model().same_candidate_page(candidate_frame(next).model()));
  next = source;
  next.context.cinfo.current_page++;
  EXPECT_FALSE(
      first.model().same_candidate_page(candidate_frame(next).model()));
  next = source;
  next.status.schema_id = L"another";
  EXPECT_FALSE(
      first.model().same_candidate_page(candidate_frame(next).model()));
  next = source;
  next.style.margin_x = -5;
  EXPECT_TRUE(candidate_frame(next).model().hidden());
  EXPECT_FALSE(candidate_frame(next).model().accepts_event(
      {7, candidate_action::Select, 0}));
}

TEST(CandidateFrame, ReversePlacementAndHitTestUseSameGeometry) {
  const candidate_frame frame(fixture());
  const auto& regular = frame.model().presentation(false);
  const auto normal = candidate_hit_rect(regular, 0);
  const RECT expected_normal{8, 18, 62, 30};
  EXPECT_TRUE(EqualRect(&normal, &expected_normal));
  const auto& reverse = frame.model().presentation(true);
  EXPECT_EQ(reverse.preedit, 27);
  EXPECT_EQ(reverse.auxiliary, 0);
  EXPECT_EQ(reverse.candidates.at(0), -1);
  EXPECT_EQ(reverse.candidates.at(1), -27);
  const auto first = candidate_hit_rect(reverse, 0);
  const auto second = candidate_hit_rect(reverse, 1);
  const RECT expected_first{8, 17, 62, 29};
  const RECT expected_second{8, 4, 62, 16};
  EXPECT_TRUE(EqualRect(&first, &expected_first));
  EXPECT_TRUE(EqualRect(&second, &expected_second));
  const auto invalid = candidate_hit_rect(reverse, -1);
  EXPECT_TRUE(IsRectEmpty(&invalid));
  auto empty = fixture();
  empty.layout.candidates.clear();
  EXPECT_EQ(candidate_frame(empty).model().presentation(true).preedit, 0);
}

TEST(CandidateFrame, NativeProjectionAndRustSnapshotPreserveUtf16AndStyle) {
  auto input = fixture();
  input.context.preedit.str = L"\U0001f4da\u4e2d";
  input.context.preedit.attributes.emplace_back(
      0, 2, text_attribute_type::highlighted);
  input.status.schema_name = L"\u4e2d\u6587";
  input.style.label_text_format = L"%s.";
  input.style.reserve_mark_space = true;
  input.layout.candidates[0].label = {10, 19, 20, 29};
  const candidate_frame frame(std::move(input));
  const auto& rust = frame.model();
  EXPECT_EQ(rust.revision(), frame.native().revision);
  ASSERT_EQ(rust.content().preedit.text.size(), 3u);
  EXPECT_EQ(rust.content().preedit.text.at(0), 0xd83du);
  EXPECT_EQ(rust.content().preedit.text.at(1), 0xdcdaU);
  EXPECT_EQ(rust.content().preedit.text.at(2), 0x4e2du);
  ASSERT_EQ(rust.content().preedit.attributes.size(), 1u);
  EXPECT_EQ(rust.content().preedit.attributes.at(0).range.end, 2);
  EXPECT_TRUE(rust.style().values.reserve_mark_space);
  EXPECT_EQ(rust.layout().candidates.at(0).label.right, 20);
}

TEST(CandidateFrame, UnchangedStyleSharesRustOwnerAndNewStyleInvalidatesIt) {
  auto input = fixture();
  const candidate_frame original(input);
  ++input.revision;
  input.context.cinfo.highlighted = 1;
  const candidate_frame updated(input, false, &original);
  EXPECT_EQ(&original.model().style(), &updated.model().style());
  EXPECT_TRUE(original.model().same_hit_geometry(updated.model()));
  ++input.revision;
  input.style.hilite_padding_x += 1;
  const candidate_frame changed(input, false, &updated);
  EXPECT_NE(&updated.model().style(), &changed.model().style());
  EXPECT_EQ(changed.model().style().values.hilite_padding_x,
            input.style.hilite_padding_x);
  EXPECT_FALSE(updated.model().same_hit_geometry(changed.model()));
}

TEST(CandidateFrame, UnhighlightedCandidateCommitsOnSingleClick) {
  const auto com = wil::CoInitializeEx(COINIT_APARTMENTTHREADED);
  auto model = std::make_shared<ui_model>();
  model->style.layout_type = ui_style::layout_kind::layout_vertical;
  model->style.font_face = L"Segoe UI";
  model->style.font_point = 14;
  model->style.margin_x = model->style.margin_y = 8;
  model->style.hover_type = ui_style::hover_mode::none;
  model->style.inline_preedit = true;
  model->style.client_caps = inline_preedit_capable;
  model->style.reserve_mark_space = true;
  model->context.preedit.str = L"abc";
  model->context.cinfo.candies = {ipc_text(L"first"), ipc_text(L"second")};
  model->context.cinfo.labels = {ipc_text(L"1"), ipc_text(L"2")};
  model->context.cinfo.comments = {ipc_text(), ipc_text()};
  model->context.cinfo.highlighted = 0;
  model->status.composing = true;
  model->in_server = true;
  int selections = 0, highlights = 0;
  model->callback = [&](size_t* selection, size_t* highlight, bool*, bool*) {
    if (selection) {
      EXPECT_EQ(*selection, 1u);
      ++selections;
    }
    if (highlight) {
      EXPECT_EQ(*highlight, 1u);
      ++highlights;  // Deliberately do not update the engine's highlight.
    }
  };
  auto panel = std::make_shared<weasel_panel>(model);
  ASSERT_TRUE(panel->create(nullptr));
  panel->refresh();
  SendMessageW(panel->hwnd(), WM_PAINT, 0, 0);
  const auto frame = panel->current_frame();
  ASSERT_TRUE(frame);
  ASSERT_EQ(frame->count(), 2);
  const auto& geometry = frame->model().presentation(panel->is_reversed());
  const auto rect = candidate_hit_rect(geometry, 1);
  ASSERT_FALSE(IsRectEmpty(&rect));
  const auto point =
      MAKELPARAM((rect.left + rect.right) / 2, (rect.top + rect.bottom) / 2);
  SendMessageW(panel->hwnd(), WM_LBUTTONDOWN, MK_LBUTTON, point);
  EXPECT_EQ(selections, 0);
  EXPECT_EQ(highlights, 1);
  SendMessageW(panel->hwnd(), WM_LBUTTONUP, 0, point);
  EXPECT_EQ(selections, 1);
  EXPECT_EQ(highlights, 1);
  SendMessageW(panel->hwnd(), WM_LBUTTONUP, 0, point);
  EXPECT_EQ(selections, 1);
  // A release outside the nonactivating HWND is not delivered. Moving the
  // mouse back with no button held must discard that press.
  SendMessageW(panel->hwnd(), WM_LBUTTONDOWN, MK_LBUTTON, point);
  SendMessageW(panel->hwnd(), WM_MOUSEMOVE, 0, point);
  SendMessageW(panel->hwnd(), WM_LBUTTONUP, 0, point);
  EXPECT_EQ(selections, 1);
  EXPECT_EQ(highlights, 2);
  // Press changes the highlight even if mouse-up misses the candidate.
  SendMessageW(panel->hwnd(), WM_LBUTTONDOWN, MK_LBUTTON, point);
  EXPECT_EQ(highlights, 3);
  model->context.cinfo.highlighted = 1;
  model->context.preedit.str = L"a bc";
  panel->refresh();
  // Highlight acknowledgement changes the preedit, but candidate geometry
  // remains unchanged. A release before the next paint still commits once.
  SendMessageW(panel->hwnd(), WM_LBUTTONUP, 0, point);
  EXPECT_EQ(selections, 2);
  SendMessageW(panel->hwnd(), WM_PAINT, 0, 0);
  SendMessageW(panel->hwnd(), WM_LBUTTONDOWN, MK_LBUTTON, point);
  SendMessageW(panel->hwnd(), WM_LBUTTONUP, 0, MAKELPARAM(0, 0));
  EXPECT_EQ(selections, 2);
  EXPECT_EQ(model->context.cinfo.highlighted, 1);
  panel->destroy_window();
}

TEST(CandidateFrame, WindowRejectsReleaseAfterCandidateReplacement) {
  const auto com = wil::CoInitializeEx(COINIT_APARTMENTTHREADED);
  candidate_ui ui;
  auto& style = ui.style();
  style.layout_type = ui_style::layout_kind::layout_vertical;
  style.font_face = L"Segoe UI";
  style.font_point = 14;
  style.margin_x = style.margin_y = 8;
  style.hilite_padding_x = style.hilite_padding_y = 3;
  style.hilited_candidate_back_color = 0xff225599;
  style.hover_type = ui_style::hover_mode::none;
  ipc_context input;
  input.cinfo.candies.emplace_back(L"candidate");
  input.cinfo.labels.emplace_back(L"1");
  input.cinfo.comments.emplace_back();
  ipc_status status;
  status.composing = true;
  status.schema_id = L"fixture";
  int selections = 0;
  ui.set_ui_callback([&](size_t* selection, size_t*, bool*, bool*) {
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
  model->in_server = true;  // hidden synthetic hit-testing fixture
  model->style = ui.style();
  model->callback = ui.callback();
  auto panel = std::make_shared<weasel_panel>(model);
  ASSERT_TRUE(panel->create(nullptr));
  panel->refresh();
  SendMessageW(panel->hwnd(), WM_PAINT, 0, 0);
  // Hidden, synthetic UI only; no input is sent into other applications.
  const auto frame = panel->current_frame();
  ASSERT_TRUE(frame);
  ASSERT_EQ(frame->count(), 1);
  const auto click_point = [&]() {
    const auto& offsets = frame->model().presentation(panel->is_reversed());
    const auto rect = candidate_hit_rect(offsets, 0);
    EXPECT_FALSE(IsRectEmpty(&rect));
    return MAKELPARAM((rect.left + rect.right) / 2,
                      (rect.top + rect.bottom) / 2);
  };
  const auto point = click_point();
  SendMessageW(panel->hwnd(), WM_LBUTTONDOWN, MK_LBUTTON, point);
  SendMessageW(panel->hwnd(), WM_LBUTTONUP, 0, point);
  ASSERT_EQ(selections, 1);
  SendMessageW(panel->hwnd(), WM_LBUTTONDOWN, MK_LBUTTON, point);
  panel->refresh();  // Same semantic page, new frame.
  SendMessageW(panel->hwnd(), WM_LBUTTONUP, 0, point);
  ASSERT_EQ(selections, 2);
  SendMessageW(panel->hwnd(), WM_LBUTTONDOWN, MK_LBUTTON, point);
  input.cinfo.candies.at(0).str = L"replacement";
  model->context = input;
  panel->refresh();
  SendMessageW(panel->hwnd(), WM_LBUTTONUP, 0, point);
  EXPECT_EQ(selections, 2);
  // A new page has been computed but not painted yet: a press is ignored too.
  SendMessageW(panel->hwnd(), WM_LBUTTONDOWN, MK_LBUTTON, point);
  SendMessageW(panel->hwnd(), WM_LBUTTONUP, 0, point);
  EXPECT_EQ(selections, 2);
  panel->destroy_window();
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
  model->in_server = true;  // hidden synthetic hit-testing fixture
  auto panel = std::make_shared<weasel_panel>(model);
  ASSERT_TRUE(panel->create(nullptr));
  panel->refresh();
  SendMessageW(panel->hwnd(), WM_PAINT, 0, 0);
  const auto frame = panel->current_frame();
  ASSERT_TRUE(frame);
  const auto hwnd = panel->hwnd();
  std::weak_ptr<weasel_panel> observed = panel;
  bool selected = false;
  model->callback = [&](size_t* selection, size_t*, bool*, bool*) {
    if (!selection)
      return;
    selected = true;
    panel->destroy_window();
    panel->release_all_resources();
    panel.reset();
    EXPECT_FALSE(observed.expired());
  };
  const auto& offsets = frame->model().presentation(panel->is_reversed());
  const auto rect = candidate_hit_rect(offsets, 0);
  const auto point =
      MAKELPARAM((rect.left + rect.right) / 2, (rect.top + rect.bottom) / 2);
  SendMessageW(hwnd, WM_LBUTTONDOWN, MK_LBUTTON, point);
  SendMessageW(hwnd, WM_LBUTTONUP, 0, point);
  EXPECT_TRUE(selected);
  EXPECT_TRUE(observed.expired());
  EXPECT_FALSE(IsWindow(hwnd));
}

TEST(CandidateFrame, FirstShowWaitsForCurrentCaretAndRecreatesSafely) {
  const auto com = wil::CoInitializeEx(COINIT_APARTMENTTHREADED);
  auto model = std::make_shared<ui_model>();
  model->style.font_face = L"Segoe UI";
  model->style.font_point = 14;
  model->style.shadow_radius = 0;
  model->style.margin_x = model->style.margin_y = 8;
  model->context.cinfo.candies.emplace_back(L"fixture");
  model->context.cinfo.labels.emplace_back(L"1");
  model->context.cinfo.comments.emplace_back();
  model->status.composing = true;
  auto panel = std::make_shared<weasel_panel>(model);
  RECT area{};
  ASSERT_TRUE(SystemParametersInfoW(SPI_GETWORKAREA, 0, &area, 0));
  const RECT first{area.left + 240, area.top + 160, area.left + 242,
                   area.top + 184};
  const RECT second{area.left + 360, area.top + 240, area.left + 362,
                    area.top + 264};
  ASSERT_TRUE(panel->create(nullptr));
  panel->refresh();
  panel->show_window(SW_SHOWNA);
  EXPECT_FALSE(IsWindowVisible(panel->hwnd()));
  panel->move_to(first);
  ASSERT_TRUE(IsWindowVisible(panel->hwnd()));
  RECT placed{};
  ASSERT_TRUE(GetWindowRect(panel->hwnd(), &placed));
  EXPECT_EQ(placed.left, first.left);
  EXPECT_GE(placed.top, first.bottom);
  // A one-pixel host layout refinement must not move a visible candidate.
  const RECT refined{first.left, first.top - 1, first.right, first.bottom - 1};
  panel->move_to(refined);
  RECT stable{};
  ASSERT_TRUE(GetWindowRect(panel->hwnd(), &stable));
  EXPECT_TRUE(EqualRect(&stable, &placed));
  // A genuine caret move must still reposition the same window.
  const RECT moved{first.left, first.top + 20, first.right, first.bottom + 20};
  panel->move_to(moved);
  ASSERT_TRUE(GetWindowRect(panel->hwnd(), &stable));
  EXPECT_EQ(stable.top, placed.top + 20);
  panel->destroy_window();
  ASSERT_TRUE(panel->create(nullptr));
  panel->refresh();
  panel->show_window(SW_SHOWNA);
  EXPECT_FALSE(IsWindowVisible(panel->hwnd()));
  panel->destroy_window();
  ASSERT_TRUE(panel->create(nullptr));
  // A new caret received before layout must not be discarded.
  panel->move_to(second);
  panel->refresh();
  panel->show_window(SW_SHOWNA);
  ASSERT_TRUE(IsWindowVisible(panel->hwnd()));
  ASSERT_TRUE(GetWindowRect(panel->hwnd(), &placed));
  EXPECT_EQ(placed.left, second.left);
  EXPECT_GE(placed.top, second.bottom);
  panel->destroy_window();
}

// Reproduces the initial-versus-settled shadow offset seen in the QQ trace.
// A fresh caret came before layout; the initial show must already use the
// same correction as a subsequent real move, even if no layout change follows.
TEST(CandidateFrame, FirstShowAppliesShadowOffsetBeforeCaretRefinement) {
  const auto com = wil::CoInitializeEx(COINIT_APARTMENTTHREADED);
  auto model = std::make_shared<ui_model>();
  model->style.font_face = L"Segoe UI";
  model->style.font_point = 14;
  model->style.margin_x = model->style.margin_y = 8;
  model->style.shadow_radius = 16;
  model->style.shadow_offset_y = 8;
  model->style.shadow_color = 0x80000000;
  model->context.cinfo.candies.emplace_back(L"fixture");
  model->context.cinfo.labels.emplace_back(L"1");
  model->context.cinfo.comments.emplace_back();
  model->status.composing = true;
  auto panel = std::make_shared<weasel_panel>(model);
  RECT work{};
  ASSERT_TRUE(SystemParametersInfoW(SPI_GETWORKAREA, 0, &work, 0));
  const RECT caret{work.left + 240, work.top + 160, work.left + 240,
                   work.top + 198};
  ASSERT_TRUE(panel->create(nullptr));
  panel->move_to(caret);
  panel->refresh();
  panel->show_window(SW_SHOWNA);
  ASSERT_TRUE(IsWindowVisible(panel->hwnd()));
  const auto frame = panel->current_frame();
  ASSERT_TRUE(frame);
  ASSERT_GT(frame->native().layout.offset_y, 0);
  RECT initial{};
  ASSERT_TRUE(GetWindowRect(panel->hwnd(), &initial));
  EXPECT_EQ(initial.top, caret.bottom + 6 - frame->native().layout.offset_y);
  // QQ's actual ETW sequence first moves both horizontal edges by two
  // physical pixels, then restores X and shortens the extent by two pixels.
  auto shifted = caret;
  shifted.left -= 2;
  shifted.right -= 2;
  panel->move_to(shifted);
  RECT unchanged{};
  ASSERT_TRUE(GetWindowRect(panel->hwnd(), &unchanged));
  EXPECT_TRUE(EqualRect(&initial, &unchanged));
  auto refined = caret;
  refined.bottom -= 2;
  panel->move_to(refined);
  ASSERT_TRUE(GetWindowRect(panel->hwnd(), &unchanged));
  EXPECT_TRUE(EqualRect(&initial, &unchanged));
  auto moved = caret;
  moved.top += 20;
  moved.bottom += 20;
  panel->move_to(moved);
  RECT settled{};
  ASSERT_TRUE(GetWindowRect(panel->hwnd(), &settled));
  EXPECT_EQ(settled.top, initial.top + 20);
  panel->destroy_window();
}

TEST(CandidateFrame, IndependentFirstShowCannotUseDefaultOrigin) {
  const auto com = wil::CoInitializeEx(COINIT_APARTMENTTHREADED);
  auto model = std::make_shared<ui_model>();
  model->style.font_face = L"Segoe UI";
  model->style.font_point = 14;
  model->style.independent_render_mode = 9;
  model->context.cinfo.candies.emplace_back(L"fixture");
  model->context.cinfo.labels.emplace_back(L"1");
  model->context.cinfo.comments.emplace_back();
  model->status.composing = true;
  auto panel = std::make_shared<weasel_panel>(model);
  ASSERT_TRUE(panel->create(nullptr));
  panel->refresh();
  panel->show_window(SW_SHOWNA);
  // Without a valid caret the renderer must not be contacted and its
  // default-origin HWND must remain hidden, even after a stale ready event.
  SendMessageW(panel->hwnd(), WM_APP + 2, 0, 0);
  EXPECT_FALSE(IsWindowVisible(panel->hwnd()));
  panel->destroy_window();
}

TEST(CandidateFrame, RendererOwnedModeDoesNotRetainLocalFrame) {
  if (!graphics::renderer_owned_mode(26))
    GTEST_SKIP() << "independent presentation not compiled";
  const auto com = wil::CoInitializeEx(COINIT_APARTMENTTHREADED);
  auto model = std::make_shared<ui_model>();
  model->style.font_face = L"Segoe UI";
  model->style.font_point = 14;
  model->context.cinfo.candies.emplace_back(L"fixture");
  model->context.cinfo.labels.emplace_back(L"1");
  model->context.cinfo.comments.emplace_back();
  model->status.composing = true;
  auto panel = std::make_shared<weasel_panel>(model);
  ASSERT_TRUE(panel->create(nullptr));
  panel->refresh();
  panel->move_to({100, 100, 102, 123});
  panel->show_window(SW_SHOWNA);
  ASSERT_TRUE(panel->is_shown());
  ASSERT_TRUE(panel->current_frame());
  panel->show_window(SW_HIDE);
  // The mode switch must discard local graphics without submitting a frame
  // while hidden; no connection is made to the user's installed renderer.
  model->style.independent_render_mode = 26;
  panel->refresh();
  EXPECT_FALSE(panel->is_shown());
  EXPECT_FALSE(panel->current_frame());
  model->style.independent_render_mode = 0;
  panel->refresh();
  ASSERT_TRUE(panel->current_frame());
  panel->show_window(SW_SHOWNA);
  EXPECT_TRUE(panel->is_shown());
  panel->destroy_window();
}
TEST(CandidateFrame, HostCancelsTimersOnDestroyAndRecreate) {
  const auto com = wil::CoInitializeEx(COINIT_APARTMENTTHREADED);
  auto model = std::make_shared<ui_model>();
  model->style.font_face = L"Segoe UI";
  model->style.font_point = 14;
  auto panel = std::make_shared<weasel_panel>(model);
  ASSERT_TRUE(panel->create(nullptr));
  const auto first = panel->hwnd();
  constexpr WPARAM auto_hide_timer = 20241107;
  panel->show_with_timeout(60000);
  ASSERT_TRUE(panel->is_counting_down());
  SendMessageW(first, WM_TIMER, auto_hide_timer, 0);
  EXPECT_FALSE(panel->is_counting_down());
  panel->show_with_timeout(60000);
  ASSERT_TRUE(panel->is_counting_down());
  panel->destroy_window();
  EXPECT_FALSE(IsWindow(first));
  ASSERT_TRUE(panel->create(nullptr));
  EXPECT_FALSE(panel->is_counting_down());
  panel->show_window(SW_SHOWNA);
  SendMessageW(panel->hwnd(), WM_TIMER, auto_hide_timer, 0);
  EXPECT_TRUE(IsWindowVisible(panel->hwnd()));
  panel->destroy_window();
}

TEST(CandidateFrame, LabelFormatMatchesLegacyWideStringSyntax) {
  constexpr std::wstring_view label = L"abc";
  for (const auto format : {L"%s.", L"[%s] %%", L"%-5.2s", L"%05s", L"%ls",
                            L"%ws", L"%lS", L"%wS", L"literal"}) {
    std::array<wchar_t, 128> expected{};
    ASSERT_GE(
        swprintf_s(expected.data(), expected.size(), format, label.data()), 0);
    const std::wstring_view fmt(format);
    // NOLINTBEGIN(cppcoreguidelines-pro-type-reinterpret-cast)
    const auto actual = layout_data::format_candidate_label(
        {reinterpret_cast<const std::uint16_t*>(label.data()), label.size()},
        {reinterpret_cast<const std::uint16_t*>(fmt.data()), fmt.size()});
    // NOLINTEND(cppcoreguidelines-pro-type-reinterpret-cast)
    EXPECT_EQ(std::wstring(actual.begin(), actual.end()), expected.data());
  }
}

TEST(CandidateFrame, WindowRoutesPageHoverAndWheelThroughRust) {
  const auto com = wil::CoInitializeEx(COINIT_APARTMENTTHREADED);
  auto model = std::make_shared<ui_model>();
  model->style.font_face = model->style.label_font_face = L"Segoe UI";
  model->style.font_point = 14;
  model->style.label_font_point = 12;
  model->style.margin_x = model->style.margin_y = 8;
  model->style.hilite_padding_x = model->style.hilite_padding_y = 2;
  model->style.prevpage_color = model->style.nextpage_color = 0xff112233;
  model->style.hover_type = ui_style::hover_mode::hilite;
  model->context.preedit.str = L"abc";
  model->context.cinfo.candies = {ipc_text(L"one"), ipc_text(L"two")};
  model->context.cinfo.labels = {ipc_text(L"1"), ipc_text(L"2")};
  model->context.cinfo.comments = {ipc_text(), ipc_text()};
  model->context.cinfo.current_page = 1;
  model->status.composing = true;
  model->in_server = true;  // hidden synthetic hit-testing fixture
  auto panel = std::make_shared<weasel_panel>(model);
  std::vector<bool> pages, wheels;
  std::vector<size_t> highlights;
  model->callback = [&](size_t*, size_t* highlight, bool* page, bool* wheel) {
    if (highlight) {
      highlights.push_back(*highlight);
      model->context.cinfo.highlighted = static_cast<int>(*highlight);
      panel->refresh();
    }
    if (page)
      pages.push_back(*page);
    if (wheel)
      wheels.push_back(*wheel);
  };
  ASSERT_TRUE(panel->create(nullptr));
  panel->refresh();
  SendMessageW(panel->hwnd(), WM_PAINT, 0, 0);
  const auto frame = panel->current_frame();
  ASSERT_TRUE(frame);
  const auto& geometry = frame->model().presentation(panel->is_reversed());
  const auto center = [](const layout_data::Rect& rect) {
    return MAKELPARAM((rect.left + rect.right) / 2,
                      (rect.top + rect.bottom) / 2);
  };
  ASSERT_GT(geometry.previous_page.right, geometry.previous_page.left);
  ASSERT_GT(geometry.next_page.right, geometry.next_page.left);
  SendMessageW(panel->hwnd(), WM_LBUTTONDOWN, MK_LBUTTON,
               center(geometry.previous_page));
  SendMessageW(panel->hwnd(), WM_LBUTTONDOWN, MK_LBUTTON,
               center(geometry.next_page));
  EXPECT_EQ(pages, (std::vector<bool>{false, true}));
  SendMessageW(panel->hwnd(), WM_MOUSEWHEEL, MAKEWPARAM(0, WHEEL_DELTA), 0);
  SendMessageW(panel->hwnd(), WM_MOUSEWHEEL, MAKEWPARAM(0, -WHEEL_DELTA), 0);
  EXPECT_EQ(wheels, (std::vector<bool>{false, true}));
  ASSERT_EQ(geometry.hits.size(), 2u);
  SendMessageW(panel->hwnd(), WM_MOUSEMOVE, 0, center(geometry.hits.at(0)));
  SendMessageW(panel->hwnd(), WM_MOUSEMOVE, 0, center(geometry.hits.at(1)));
  EXPECT_EQ(highlights, (std::vector<size_t>{1}));
  panel->destroy_window();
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
  void resize_fonts(const ui_style&, font_points) override {}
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
  for (const auto type : {ui_style::layout_kind::layout_vertical,
                          ui_style::layout_kind::layout_horizontal,
                          ui_style::layout_kind::layout_vertical_text}) {
    style.layout_type = type;
    const auto result = build_candidate_frame(input.context, input.status,
                                              style, false, {}, metrics, 9);
    ASSERT_TRUE(result);
    EXPECT_EQ(result->native().revision, 9u);
    EXPECT_EQ(result->count(), 2);
    EXPECT_GT(result->native().layout.size.cx, 0);
    EXPECT_GT(result->native().layout.size.cy, 0);
  }
}
}  // namespace
