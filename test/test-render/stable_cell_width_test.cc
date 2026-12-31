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

ui_style cell_style(ui_style::layout_kind layout) {
  ui_style style;
  style.layout_type = layout;
  style.font_face =
      L"Segoe UI,Microsoft YaHei UI,Yu Gothic UI,Malgun Gothic,Segoe UI Emoji";
  style.label_font_face = L"Segoe UI";
  style.comment_font_face = style.font_face;
  style.font_point = 16;
  style.label_font_point = 10;
  style.comment_font_point = 12;
  style.label_text_format = L"%s.";
  style.margin_x = style.margin_y = 10;
  style.hilite_spacing = 5;
  style.candidate_spacing = 6;
  style.hilite_padding_x = style.hilite_padding_y = 3;
  style.reserve_mark_space = true;
  style.comment_text_color = style.hilited_comment_text_color = 0xff112233;
  return style;
}

class StableCellWidth : public testing::TestWithParam<ui_style::layout_kind> {
 protected:
  const wil::unique_couninitialize_call com_ =
      wil::CoInitializeEx(COINIT_APARTMENTTHREADED);
  void TearDown() override {
    D2D::ReleaseDeferred();
    DeviceResources::Get().Reset();
  }
};

TEST_P(StableCellWidth, VerticalTextKeepsNativeWidths) {
  D2D device(cell_style(GetParam()));
  device.InitDirectWriteResources();
  d2d_layout_metrics metrics(device);
  for (const auto role : {text_role::candidate, text_role::comment}) {
    auto& format = role == text_role::candidate ? device.pTextFormat
                                                : device.pCommentFormat;
    ASSERT_TRUE(format);
    for (const auto* value :
         {L"\u8f93\u5165\u6cd5", L"\u4e66", L"\u304b\u3099", L"\ud55c",
          L"\uff21", L"\U0001f4d6", L"\U0001f469\u200d\U0001f4bb",
          L"\U0001f44d\U0001f3fb", L"A\u6570z", L"WWW"}) {
      const std::wstring text(value);
      SCOPED_TRACE(testing::PrintToString(text));
      SIZE natural{};
      device.GetTextSize(text, text.size(), format, &natural);
      const auto measured = metrics.measure(text, role);
      EXPECT_EQ(measured.cx, natural.cx);
      EXPECT_EQ(measured.cy, natural.cy);
    }
  }
}

TEST_P(StableCellWidth, RepresentativeGlyphsFitColumnFloor) {
  D2D device(cell_style(GetParam()));
  device.InitDirectWriteResources();
  d2d_layout_metrics metrics(device);
  for (const auto role : {text_role::candidate, text_role::comment}) {
    const int floor = metrics.minimum_column_width(role);
    EXPECT_GT(floor, 0);
    for (const auto* value :
         {L"\u4e66", L"\u3042", L"\ud55c", L"\uff37", L"\U0001f4d6",
          L"\U0001f4da", L"\U0001f600", L"\U0001f680"}) {
      EXPECT_LE(metrics.measure(value, role).cx, floor);
    }
    EXPECT_EQ(metrics.minimum_column_width(role), floor);
  }
}

TEST_P(StableCellWidth, ProportionalAndWrappedTextKeepNaturalLayout) {
  auto style = cell_style(GetParam());
  style.max_width = 130;
  D2D device(style);
  device.InitDirectWriteResources();
  d2d_layout_metrics metrics(device);
  // Width stabilization must not touch proportional strings, preedit, or
  // labels.
  for (const auto* value :
       {L"abc", L"WWWW", L"\uff76\uff85", L"e\u0301",
        L"\u0645\u0631\u062d\u0628\u0627",
        L"\u4f60\u597d\u4e16\u754c\u4e2d\u6587\u6d4b\u8bd5\u6362\u884c"}) {
    SIZE natural{};
    const std::wstring text(value);
    device.GetTextSize(text, text.length(), device.pTextFormat, &natural);
    const auto measured = metrics.measure(text, text_role::candidate);
    SCOPED_TRACE(testing::PrintToString(text));
    EXPECT_EQ(measured.cx, natural.cx);
    EXPECT_EQ(measured.cy, natural.cy);
  }
  EXPECT_LT(metrics.measure(L"iii", text_role::candidate).cx,
            metrics.measure(L"WWW", text_role::candidate).cx);
  SIZE natural{};
  const std::wstring preedit = L"\u4f60\U0001f4d6";
  device.GetTextSize(preedit, preedit.length(), device.pPreeditFormat,
                     &natural);
  EXPECT_EQ(metrics.measure(preedit, text_role::preedit).cx, natural.cx);
  EXPECT_EQ(metrics.measure(preedit, text_role::preedit).cy, natural.cy);
}

ipc_context cells(bool emoji) {
  ipc_context context;
  context.preedit.str = L"shu";
  context.cinfo.candies = {ipc_text(L"\u6570"),
                           ipc_text(L"\u4e66"),
                           ipc_text(emoji ? L"\U0001f4d6" : L"\u4fde"),
                           ipc_text(emoji ? L"\U0001f4da" : L"\u65a9"),
                           ipc_text(L"\u6728"),
                           ipc_text(L"\u5c5e")};
  for (int i = 0; i < 6; ++i) {
    context.cinfo.labels.emplace_back(std::to_wstring(i + 1));
    context.cinfo.comments.emplace_back(L"");
  }
  return context;
}

TEST_P(StableCellWidth, ReplacementKeepsWindowAndCandidateHitGeometry) {
  const auto style = cell_style(GetParam());
  D2D device(style);
  device.InitDirectWriteResources();
  d2d_layout_metrics metrics(device);
  ipc_status status;
  status.composing = true;
  const auto before = build_candidate_frame(cells(false), status, style, false,
                                            {0, 0, 900, 600}, metrics, 1);
  const auto after = build_candidate_frame(cells(true), status, style, false,
                                           {0, 0, 900, 600}, metrics, 2);
  ASSERT_TRUE(before);
  ASSERT_TRUE(after);
  EXPECT_EQ(before->native().layout.size.cx, after->native().layout.size.cx);
  EXPECT_EQ(before->native().layout.size.cy, after->native().layout.size.cy);
  ASSERT_EQ(before->native().layout.candidates.size(),
            after->native().layout.candidates.size());
  for (std::size_t i = 0; i < before->native().layout.candidates.size(); ++i) {
    EXPECT_TRUE(EqualRect(&before->native().layout.candidates.at(i).bounds,
                          &after->native().layout.candidates.at(i).bounds));
    const auto& old_text = before->native().layout.candidates.at(i).text;
    const auto& new_text = after->native().layout.candidates.at(i).text;
    EXPECT_EQ(old_text.left, new_text.left);
    EXPECT_EQ(old_text.top, new_text.top);
    EXPECT_EQ(rect_height(old_text), rect_height(new_text));
    const auto natural = metrics.measure(
        after->native().context.cinfo.candies.at(i).str, text_role::candidate);
    EXPECT_EQ(rect_width(new_text), natural.cx);
  }
}

TEST(StableCellWidthCompatibility, LongVerticalCandidateGrowsNaturally) {
  const auto com = wil::CoInitializeEx(COINIT_APARTMENTTHREADED);
  const auto cleanup = wil::scope_exit([] {
    D2D::ReleaseDeferred();
    DeviceResources::Get().Reset();
  });
  const auto style = cell_style(ui_style::layout_kind::layout_vertical);
  D2D device(style);
  device.InitDirectWriteResources();
  d2d_layout_metrics metrics(device);
  ipc_status status;
  status.composing = true;
  auto context = cells(false);
  const auto short_frame =
      build_candidate_frame(context, status, style, false, {}, metrics, 1);
  ASSERT_TRUE(short_frame);
  context.cinfo.candies.at(0).str = L"\u8f93\u5165\u6cd5";
  const auto long_frame =
      build_candidate_frame(context, status, style, false, {}, metrics, 2);
  ASSERT_TRUE(long_frame);
  const auto native_width =
      metrics.measure(context.cinfo.candies.at(0).str, text_role::candidate).cx;
  const auto floor = metrics.minimum_column_width(text_role::candidate);
  ASSERT_GT(native_width, floor);
  EXPECT_EQ(rect_width(long_frame->native().layout.candidates.at(0).text),
            native_width);
  EXPECT_EQ(long_frame->native().layout.size.cx -
                short_frame->native().layout.size.cx,
            native_width - floor);
}

TEST_P(StableCellWidth, DefaultFontFallbackAndDpi) {
  auto style = cell_style(GetParam());
  style.font_face =
      L"Segoe UI Emoji, Microsoft YaHei, SF Pro, Noto Color Emoji";
  style.label_font_face = style.comment_font_face = L"Microsoft YaHei";
  style.font_point = 13;
  style.label_font_point = 11;
  style.comment_font_point = 12;
  LONG previous_width = 0;
  for (const float dpi : {96.0f, 120.0f, 144.0f, 192.0f}) {
    SCOPED_TRACE(dpi);
    D2D device(style);
    device.m_dpiScaleFontPoint = dpi / 72.0f;
    device.m_dpiScaleLayout = dpi / 96.0f;
    device.InitDirectWriteResources();
    ASSERT_TRUE(device.pTextFormat);
    d2d_layout_metrics metrics(device);
    const auto han = metrics.measure(L"\u6570", text_role::candidate);
    const auto floor = metrics.minimum_column_width(text_role::candidate);
    EXPECT_GT(floor, previous_width);
    previous_width = floor;
    for (const auto* value :
         {L"\u3042", L"\ud55c", L"\U0001f4d6", L"\U0001f4da",
          L"\U0001f469\u200d\U0001f4bb", L"\U00020000"}) {
      SCOPED_TRACE(testing::PrintToString(std::wstring(value)));
      const auto size = metrics.measure(value, text_role::candidate);
      const std::wstring text(value);
      SIZE natural{};
      device.GetTextSize(text, text.length(), device.pTextFormat, &natural);
      EXPECT_EQ(size.cx, natural.cx);
      EXPECT_EQ(size.cy, han.cy);
      ComPtr<IDWriteTextLayout> rendered;
      ASSERT_TRUE(SUCCEEDED(device.CreateTextLayout(
          text, text.size(), device.pTextFormat, static_cast<float>(size.cx),
          static_cast<float>(size.cy), rendered)));
      DWRITE_OVERHANG_METRICS ink{};
      ASSERT_TRUE(SUCCEEDED(rendered->GetOverhangMetrics(&ink)));
      const float actual_right =
          ink.right +
          (GetParam() == ui_style::layout_kind::layout_vertical ||
                   GetParam() ==
                       ui_style::layout_kind::layout_vertical_fullscreen
               ? (std::max)(0.0f, ink.left)
               : 0.0f);
      // Allow at most one raster-rounding pixel beyond the reserved box.
      EXPECT_LE(actual_right, 1.0f);
    }
  }
}

TEST_P(StableCellWidth, PreservesExplicitWidthLimitAndNonCandidateRoles) {
  auto style = cell_style(GetParam());
  style.max_width = 130;
  style.mark_text = L"\u25c6";
  D2D device(style);
  device.InitDirectWriteResources();
  d2d_layout_metrics metrics(device);
  const std::wstring text = L"\u4e00\u4e8c\u4e09\u56db\u4e94";
  SIZE natural{};
  device.GetTextSize(text, text.length(), device.pTextFormat, &natural);
  // A long candidate retains its own natural width, not five padded cells.
  EXPECT_LE(metrics.minimum_column_width(text_role::candidate),
            style.max_width);
  EXPECT_LT(natural.cx, style.max_width);
  EXPECT_EQ(metrics.measure(text, text_role::candidate).cx, natural.cx);
  EXPECT_EQ(metrics.measure(text, text_role::candidate).cy, natural.cy);
  for (auto role : {text_role::label, text_role::mark, text_role::preedit}) {
    auto& format = role == text_role::label     ? device.pLabelFormat
                   : role == text_role::preedit ? device.pPreeditFormat
                                                : device.pTextFormat;
    const std::wstring mark = L"\u6570\U0001f4d6";
    device.GetTextSize(mark, mark.length(), format, &natural);
    EXPECT_EQ(metrics.measure(mark, role).cx, natural.cx);
    EXPECT_EQ(metrics.measure(mark, role).cy, natural.cy);
  }
}

void expect_candidate_window_and_comments_stable(ui_style::layout_kind type) {
  auto model = std::make_shared<ui_model>();
  model->style = cell_style(type);
  model->context = cells(false);
  model->context.cinfo.comments.at(1).str = L"\u6ce8";
  model->status.composing = true;
  auto panel = std::make_shared<weasel_panel>(model);
  ASSERT_TRUE(panel->create(nullptr));
  panel->refresh();
  SendMessageW(panel->hwnd(), WM_PAINT, 0, 0);
  const auto before_frame = panel->current_frame();
  ASSERT_TRUE(before_frame);
  RECT before{};
  ASSERT_TRUE(GetClientRect(panel->hwnd(), &before));
  EXPECT_GT(rect_width(before), 0);
  model->context = cells(true);
  model->context.cinfo.comments.at(1).str = L"\U0001f4d6";
  panel->refresh();
  SendMessageW(panel->hwnd(), WM_PAINT, 0, 0);
  const auto after_frame = panel->current_frame();
  ASSERT_TRUE(after_frame);
  RECT after{};
  ASSERT_TRUE(GetClientRect(panel->hwnd(), &after));
  EXPECT_EQ(rect_width(before), rect_width(after));
  EXPECT_EQ(rect_height(before), rect_height(after));
  ASSERT_EQ(before_frame->native().layout.candidates.size(),
            after_frame->native().layout.candidates.size());
  for (std::size_t i = 0; i < before_frame->native().layout.candidates.size();
       ++i) {
    EXPECT_TRUE(
        EqualRect(&before_frame->native().layout.candidates.at(i).bounds,
                  &after_frame->native().layout.candidates.at(i).bounds));
    if (!before_frame->native().context.cinfo.comments.at(i).str.empty()) {
      const auto& old_comment =
          before_frame->native().layout.candidates.at(i).comment;
      const auto& new_comment =
          after_frame->native().layout.candidates.at(i).comment;
      EXPECT_EQ(old_comment.left, new_comment.left);
      EXPECT_EQ(old_comment.top, new_comment.top);
      EXPECT_EQ(rect_height(old_comment), rect_height(new_comment));
    }
  }
  panel->destroy_window();
}

TEST(StableCellWidthCompatibility, CandidateWindowAndCommentsStayStable) {
  const auto com = wil::CoInitializeEx(COINIT_APARTMENTTHREADED);
  expect_candidate_window_and_comments_stable(
      ui_style::layout_kind::layout_vertical);
}

TEST_P(StableCellWidth, ItalicAndMixedScriptsNeverLoseNaturalExtent) {
  auto style = cell_style(GetParam());
  style.font_face =
      L"Segoe UI:italic,Microsoft YaHei UI,Yu Gothic UI,Malgun Gothic,Segoe UI "
      L"Emoji";
  style.min_width = 150;
  D2D device(style);
  device.InitDirectWriteResources();
  d2d_layout_metrics metrics(device);
  for (const auto* value : {L"office", L"f\u6570j", L"\u4f60\u597d\U0001f4d6",
                            L"\u05e9\u05dc\u05d5\u05dd", L"\u00a9",
                            L"\u00a9\ufe0f", L"\uff76\uff9e", L"1\u20e3"}) {
    const std::wstring text(value);
    SIZE natural{};
    device.GetTextSize(text, text.length(), device.pTextFormat, &natural);
    const auto actual = metrics.measure(text, text_role::candidate);
    SCOPED_TRACE(testing::PrintToString(text));
    EXPECT_GE(actual.cx, natural.cx);
    EXPECT_EQ(actual.cy, natural.cy);
  }
  ipc_status status;
  status.composing = true;
  const auto frame = build_candidate_frame(cells(true), status, style, false,
                                           {0, 0, 900, 600}, metrics, 1);
  ASSERT_TRUE(frame);
  EXPECT_GE(frame->native().layout.size.cx, style.min_width);
}

TEST(StableCellWidthBenchmark, DISABLED_MixedCandidateMeasurement) {
  const auto com = wil::CoInitializeEx(COINIT_APARTMENTTHREADED);
  const auto cleanup = wil::scope_exit([] {
    D2D::ReleaseDeferred();
    DeviceResources::Get().Reset();
  });
  const std::array<std::wstring, 6> texts{L"\u6570",
                                          L"\u4e66",
                                          L"\U0001f4d6",
                                          L"\u4f60\u597d",
                                          L"\U0001f469\u200d\U0001f4bb",
                                          L"A\u6570z"};
  constexpr int iterations = 500;
  for (const auto type : {ui_style::layout_kind::layout_vertical,
                          ui_style::layout_kind::layout_horizontal}) {
    D2D device(cell_style(type));
    device.InitDirectWriteResources();
    const auto measure = [&](bool stable) {
      LONG checksum = 0;
      const auto start = std::chrono::steady_clock::now();
      for (int i = 0; i < iterations; ++i) {
        const int floor =
            stable && type == ui_style::layout_kind::layout_vertical
                ? device.GetMinimumColumnWidth(device.pTextFormat)
                : 0;
        for (const auto& text : texts) {
          SIZE size{};
          device.GetTextSize(text, text.length(), device.pTextFormat, &size);
          checksum += (std::max)(size.cx, static_cast<LONG>(floor));
        }
      }
      const double us = std::chrono::duration<double, std::micro>(
                            std::chrono::steady_clock::now() - start)
                            .count() /
                        iterations;
      std::cout << "cell-width-batch-us " << static_cast<int>(type) << " "
                << stable << " " << us << " checksum=" << checksum << "\n";
    };
    measure(false);
    measure(true);
    measure(true);
    measure(false);
  }
}

TEST(StableCellWidthCompatibility,
     ExplicitLineSpacingAndVerticalWritingStayNatural) {
  const auto com = wil::CoInitializeEx(COINIT_APARTMENTTHREADED);
  const auto cleanup = wil::scope_exit([] {
    D2D::ReleaseDeferred();
    DeviceResources::Get().Reset();
  });
  for (auto type : {ui_style::layout_kind::layout_horizontal,
                    ui_style::layout_kind::layout_vertical,
                    ui_style::layout_kind::layout_vertical_text,
                    ui_style::layout_kind::layout_vertical_text_fullscreen}) {
    auto style = cell_style(type);
    if (type == ui_style::layout_kind::layout_horizontal ||
        type == ui_style::layout_kind::layout_vertical) {
      style.linespacing = 150;
      style.baseline = 105;
    }
    D2D device(style);
    device.InitDirectWriteResources();
    d2d_layout_metrics metrics(device);
    for (const auto* value :
         {L"\u6570", L"\U0001f4d6", L"\u3042\ud55c", L"A\u6570z"}) {
      const std::wstring text(value);
      SIZE natural{};
      device.GetTextSize(text, text.length(), device.pTextFormat, &natural);
      const auto actual = metrics.measure(text, text_role::candidate);
      EXPECT_EQ(actual.cx, natural.cx);
      EXPECT_EQ(actual.cy, natural.cy);
    }
  }
}

INSTANTIATE_TEST_SUITE_P(
    VerticalList,
    StableCellWidth,
    testing::Values(ui_style::layout_kind::layout_vertical,
                    ui_style::layout_kind::layout_vertical_fullscreen));

TEST(StableCellWidthCompatibility, HorizontalTextUsesNaturalAdvance) {
  const auto com = wil::CoInitializeEx(COINIT_APARTMENTTHREADED);
  const auto cleanup = wil::scope_exit([] {
    D2D::ReleaseDeferred();
    DeviceResources::Get().Reset();
  });
  for (const auto type :
       {ui_style::layout_kind::layout_horizontal,
        ui_style::layout_kind::layout_horizontal_fullscreen}) {
    SCOPED_TRACE(static_cast<int>(type));
    for (const auto dpi : {96.0f, 120.0f, 144.0f, 192.0f}) {
      SCOPED_TRACE(dpi);
      D2D device(cell_style(type));
      device.m_dpiScaleFontPoint = dpi / 72.0f;
      device.m_dpiScaleLayout = dpi / 96.0f;
      device.InitDirectWriteResources();
      d2d_layout_metrics metrics(device);
      for (const auto role : {text_role::candidate, text_role::comment}) {
        auto& format = role == text_role::candidate ? device.pTextFormat
                                                    : device.pCommentFormat;
        ASSERT_TRUE(format);
        for (const auto* value :
             {L"\u8f93\u5165\u6cd5", L"\u8f93\u5165", L"\u4e66",
              L"\u304b\u3099", L"\ud55c", L"\uff21", L"\U0001f4d6",
              L"\U0001f4da", L"\U0001f469\u200d\U0001f4bb",
              L"\U0001f44d\U0001f3fb", L"A\u6570z", L"WWW",
              L"\u0031\ufe0f\u20e3", L"\U0001f1ef\U0001f1f5",
              L"\u0645\u0631\u062d\u0628\u0627", L"\uff76\uff85"}) {
          const std::wstring text(value);
          SCOPED_TRACE(testing::PrintToString(text));
          SIZE natural{};
          device.GetTextSize(text, text.size(), format, &natural);
          const auto measured = metrics.measure(text, role);
          EXPECT_EQ(measured.cx, natural.cx);
          EXPECT_EQ(measured.cy, natural.cy);
          ComPtr<IDWriteTextLayout> rendered;
          ASSERT_TRUE(SUCCEEDED(device.CreateTextLayout(
              text, text.size(), format, static_cast<float>(measured.cx),
              static_cast<float>(measured.cy), rendered)));
          float actual_size{};
          ASSERT_TRUE(SUCCEEDED(rendered->GetFontSize(0, &actual_size)));
          EXPECT_FLOAT_EQ(actual_size, format->GetFontSize());
        }
      }
    }
  }
}
}  // namespace
