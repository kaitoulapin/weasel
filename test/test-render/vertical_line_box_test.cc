#include <windows.h>
#include <wil/resource.h>
#include "legacy/candidate_frame.h"
#include "legacy/d2d_layout_metrics.h"
#include "../../weasel-tsf/ui/weasel_panel.h"
#include <gtest/gtest.h>

import std;
import weasel.geometry;

namespace {
using namespace weasel;

ui_style vertical_style(
    ui_style::layout_kind type = ui_style::layout_kind::layout_vertical) {
  ui_style style;
  style.layout_type = type;
  style.font_face = L"Segoe UI,Microsoft YaHei UI,Segoe UI Emoji";
  style.label_font_face = L"Segoe UI";
  style.comment_font_face = L"Segoe UI,Segoe UI Emoji";
  style.font_point = 16;
  style.label_font_point = 10;
  style.comment_font_point = 22;
  style.label_text_format = L"%s.";
  style.margin_x = 10;
  style.margin_y = 10;
  style.hilite_spacing = 5;
  style.candidate_spacing = 6;
  style.hilite_padding_x = 3;
  style.hilite_padding_y = 3;
  style.comment_text_color = style.hilited_comment_text_color = 0xff112233;
  style.align_type = ui_style::layout_alignment::align_bottom;
  return style;
}

ipc_context mixed_candidates() {
  ipc_context context;
  context.cinfo.candies = {ipc_text(L"abc"), ipc_text(L"\u4f60\u597d"),
                           ipc_text(L"\U0001f600"),
                           ipc_text(L"A\U0001f469\u200d\U0001f4bb")};
  for (int i = 0; i < 4; ++i) {
    context.cinfo.labels.emplace_back(std::to_wstring(i + 1));
    context.cinfo.comments.emplace_back(i == 1 ? L"\U0001f680" : L"");
  }
  context.cinfo.highlighted = 1;
  return context;
}

ipc_status composing_status() {
  ipc_status status;
  status.composing = true;
  status.schema_id = L"fixture";
  return status;
}

void expect_single_line_rows(const candidate_frame& frame, D2D& device) {
  const auto label = device.GetLineMetrics(device.pLabelFormat);
  const auto text = device.GetLineMetrics(device.pTextFormat);
  const auto comment = device.GetLineMetrics(device.pCommentFormat);
  const int shared_baseline =
      (std::max)({label.baseline, text.baseline, comment.baseline});
  const int shared_below =
      (std::max)({label.height - label.baseline, text.height - text.baseline,
                  comment.height - comment.baseline});
  const int row_height = shared_baseline + shared_below;
  const int spacing = static_cast<int>(
      static_cast<float>(frame.native().style.candidate_spacing) *
      frame.native().dpi_scale);
  ASSERT_EQ(frame.native().layout.candidates.size(), 4u);
  for (std::size_t i = 0; i < frame.native().layout.candidates.size(); ++i) {
    SCOPED_TRACE(i);
    const auto& row = frame.native().layout.candidates.at(i);
    EXPECT_EQ(rect_height(row.bounds), row_height);
    EXPECT_EQ(rect_height(row.label), label.height);
    EXPECT_EQ(rect_height(row.text), text.height);
    EXPECT_EQ(row.label.top + label.baseline, row.bounds.top + shared_baseline);
    EXPECT_EQ(row.text.top + text.baseline, row.bounds.top + shared_baseline);
    if (!frame.native().context.cinfo.comments.at(i).str.empty()) {
      EXPECT_EQ(rect_height(row.comment), comment.height);
      EXPECT_EQ(row.comment.top + comment.baseline,
                row.bounds.top + shared_baseline);
    }
    if (i != 0)
      EXPECT_EQ(row.bounds.top -
                    frame.native().layout.candidates.at(i - 1).bounds.bottom,
                spacing);
  }
}

// Recreate the actual text layouts used by the renderer and check ink extents
// instead of assuming that the typographic box clips every font equally.
void expect_ink_inside_surface(const candidate_frame& frame, D2D& device) {
  for (std::size_t i = 0; i < frame.native().layout.candidates.size(); ++i) {
    SCOPED_TRACE(i);
    const auto& row = frame.native().layout.candidates.at(i);
    const auto previous_bottom =
        i == 0 ? 0L : frame.native().layout.candidates.at(i - 1).bounds.bottom;
    const auto next_top =
        i + 1 == frame.native().layout.candidates.size()
            ? frame.native().layout.size.cy
            : frame.native().layout.candidates.at(i + 1).bounds.top;
    const auto check = [&](const RECT& rect, const std::wstring& value,
                           const PtTextFormat& format) {
      if (value.empty())
        return;
      ComPtr<IDWriteTextLayout> layout;
      ASSERT_TRUE(SUCCEEDED(device.CreateTextLayout(
          value, value.length(), format, static_cast<float>(rect_width(rect)),
          static_cast<float>(rect_height(rect)), layout)));
      ASSERT_TRUE(layout);
      DWRITE_OVERHANG_METRICS ink{};
      ASSERT_TRUE(SUCCEEDED(layout->GetOverhangMetrics(&ink)));
      const float top =
          static_cast<float>(rect.top) - (std::max)(0.0f, ink.top);
      const float bottom =
          static_cast<float>(rect.bottom) + (std::max)(0.0f, ink.bottom);
      EXPECT_GE(top, static_cast<float>(previous_bottom));
      EXPECT_LE(bottom, static_cast<float>(next_top));
    };
    check(row.text, frame.native().context.cinfo.candies.at(i).str,
          device.pTextFormat);
    check(row.label, frame.native().context.cinfo.labels.at(i).str + L".",
          device.pLabelFormat);
    check(row.comment, frame.native().context.cinfo.comments.at(i).str,
          device.pCommentFormat);
  }
}

TEST(VerticalLineBox, MixedFontsAndHighlightHaveStableRows) {
  const auto com = wil::CoInitializeEx(COINIT_APARTMENTTHREADED);
  const auto cleanup = wil::scope_exit([] {
    D2D::ReleaseDeferred();
    DeviceResources::Get().Reset();
  });
  auto style = vertical_style();
  D2D device(style);
  device.InitDirectWriteResources();
  ASSERT_TRUE(device.pTextFormat);
  d2d_layout_metrics metrics(device);
  auto context = mixed_candidates();
  const auto status = composing_status();
  const auto before =
      build_candidate_frame(context, status, style, false, {}, metrics, 1);
  ASSERT_TRUE(before);
  expect_single_line_rows(*before, device);
  expect_ink_inside_surface(*before, device);

  context.cinfo.candies.at(0).str = L"\U0001f680";
  context.cinfo.candies.at(2).str = L"ABC";
  context.cinfo.highlighted = 3;
  context.cinfo.comments.at(1).str.clear();
  context.cinfo.comments.at(3).str = L"\u6ce8";
  const auto after =
      build_candidate_frame(context, status, style, false, {}, metrics, 2);
  ASSERT_TRUE(after);
  expect_single_line_rows(*after, device);
  expect_ink_inside_surface(*after, device);
  EXPECT_EQ(before->native().layout.size.cy, after->native().layout.size.cy);
  for (std::size_t i = 0; i < before->native().layout.candidates.size(); ++i) {
    EXPECT_EQ(before->native().layout.candidates.at(i).bounds.top,
              after->native().layout.candidates.at(i).bounds.top);
    EXPECT_EQ(before->native().layout.candidates.at(i).bounds.bottom,
              after->native().layout.candidates.at(i).bounds.bottom);
  }
}

TEST(VerticalLineBox, FullscreenUsesSameBaselineAfterFontFit) {
  const auto com = wil::CoInitializeEx(COINIT_APARTMENTTHREADED);
  const auto cleanup = wil::scope_exit([] {
    D2D::ReleaseDeferred();
    DeviceResources::Get().Reset();
  });
  auto style =
      vertical_style(ui_style::layout_kind::layout_vertical_fullscreen);
  D2D device(style);
  device.InitDirectWriteResources();
  ASSERT_TRUE(device.pTextFormat);
  d2d_layout_metrics metrics(device);
  const auto frame =
      build_candidate_frame(mixed_candidates(), composing_status(), style,
                            false, {0, 0, 900, 600}, metrics, 1);
  ASSERT_TRUE(frame);
  expect_single_line_rows(*frame, device);
  expect_ink_inside_surface(*frame, device);
}

TEST(VerticalLineBox, WrappedCandidateReservesEveryLine) {
  const auto com = wil::CoInitializeEx(COINIT_APARTMENTTHREADED);
  const auto cleanup = wil::scope_exit([] {
    D2D::ReleaseDeferred();
    DeviceResources::Get().Reset();
  });
  auto style = vertical_style();
  style.max_width = 130;
  D2D device(style);
  device.InitDirectWriteResources();
  ASSERT_TRUE(device.pTextFormat);
  d2d_layout_metrics metrics(device);
  auto context = mixed_candidates();
  context.cinfo.candies.at(1).str =
      L"many words inside one long candidate with wrapping";
  const auto frame = build_candidate_frame(context, composing_status(), style,
                                           false, {}, metrics, 1);
  ASSERT_TRUE(frame);
  const auto& rows = frame->native().layout.candidates;
  ASSERT_EQ(rows.size(), 4u);
  EXPECT_GT(rect_height(rows.at(1).bounds), rect_height(rows.at(0).bounds));
  EXPECT_GT(rect_height(rows.at(1).text),
            device.GetLineMetrics(device.pTextFormat).height);
  EXPECT_GE(rows.at(1).bounds.bottom, rows.at(1).text.bottom);
  EXPECT_EQ(rows.at(2).bounds.top - rows.at(1).bounds.bottom,
            style.candidate_spacing);
  EXPECT_EQ(
      rows.at(1).label.top +
          device.GetLineMetrics(device.pLabelFormat).baseline,
      rows.at(1).text.top + device.GetLineMetrics(device.pTextFormat).baseline);
}

TEST(VerticalLineBox, RealHiddenCandidateWindowKeepsItsHeight) {
  const auto com = wil::CoInitializeEx(COINIT_APARTMENTTHREADED);
  auto model = std::make_shared<ui_model>();
  model->style = vertical_style();
  model->context = mixed_candidates();
  model->status = composing_status();
  auto panel = std::make_shared<weasel_panel>(model);
  ASSERT_TRUE(panel->create(nullptr));
  panel->refresh();
  SendMessageW(panel->hwnd(), WM_PAINT, 0, 0);
  const auto before_frame = panel->current_frame();
  ASSERT_TRUE(before_frame);
  RECT before{};
  ASSERT_TRUE(GetClientRect(panel->hwnd(), &before));
  ASSERT_GT(rect_height(before), 0);
  model->context.cinfo.candies.at(0).str = L"🚀";
  model->context.cinfo.candies.at(2).str = L"ABC";
  model->context.cinfo.comments.at(1).str.clear();
  model->context.cinfo.comments.at(3).str = L"注";
  model->context.cinfo.highlighted = 3;
  panel->refresh();
  SendMessageW(panel->hwnd(), WM_PAINT, 0, 0);
  const auto after_frame = panel->current_frame();
  ASSERT_TRUE(after_frame);
  RECT after{};
  ASSERT_TRUE(GetClientRect(panel->hwnd(), &after));
  EXPECT_EQ(before_frame->native().layout.size.cy,
            after_frame->native().layout.size.cy);
  EXPECT_EQ(rect_height(before), rect_height(after));
  panel->destroy_window();
}

TEST(VerticalLineBox, ExplicitSpacingRetainsLegacyAlignment) {
  const auto com = wil::CoInitializeEx(COINIT_APARTMENTTHREADED);
  const auto cleanup = wil::scope_exit([] {
    D2D::ReleaseDeferred();
    DeviceResources::Get().Reset();
  });
  auto style = vertical_style();
  style.linespacing = 150;
  style.baseline = 105;
  D2D device(style);
  device.InitDirectWriteResources();
  ASSERT_TRUE(device.pTextFormat);
  d2d_layout_metrics metrics(device);
  auto context = mixed_candidates();
  const auto frame = build_candidate_frame(context, composing_status(), style,
                                           false, {}, metrics, 1);
  ASSERT_TRUE(frame);
  const auto& rows = frame->native().layout.candidates;
  ASSERT_EQ(rows.size(), 4u);
  EXPECT_EQ(rows.at(1).label.bottom, rows.at(1).text.bottom);
  EXPECT_EQ(rows.at(1).comment.bottom, rows.at(1).text.bottom);
  EXPECT_GT(rect_height(rows.at(1).bounds), rect_height(rows.at(0).bounds));
  DWRITE_LINE_SPACING_METHOD spacing_method{};
  FLOAT spacing{}, baseline{};
  ASSERT_TRUE(SUCCEEDED(device.pTextFormat->GetLineSpacing(
      &spacing_method, &spacing, &baseline)));
  EXPECT_EQ(spacing_method, DWRITE_LINE_SPACING_METHOD_UNIFORM);
  EXPECT_FLOAT_EQ(spacing, device.pTextFormat->GetFontSize() * 1.5f);
  EXPECT_FLOAT_EQ(baseline, device.pTextFormat->GetFontSize() * 1.05f);
}

TEST(VerticalLineBox, VerticalWritingRetainsNaturalSpacing) {
  const auto com = wil::CoInitializeEx(COINIT_APARTMENTTHREADED);
  const auto cleanup = wil::scope_exit([] {
    D2D::ReleaseDeferred();
    DeviceResources::Get().Reset();
  });
  auto style = vertical_style(ui_style::layout_kind::layout_vertical_text);
  D2D device(style);
  device.InitDirectWriteResources();
  ASSERT_TRUE(device.pTextFormat);
  DWRITE_LINE_SPACING_METHOD spacing_method{};
  FLOAT spacing{}, baseline{};
  ASSERT_TRUE(SUCCEEDED(device.pTextFormat->GetLineSpacing(
      &spacing_method, &spacing, &baseline)));
  EXPECT_EQ(spacing_method, DWRITE_LINE_SPACING_METHOD_DEFAULT);
}
}  // namespace
