#include "legacy/candidate_frame.h"
#include "legacy/d2d_layout_metrics.h"
#include "legacy/tip_device.h"
#include <gtest/gtest.h>
#include <wil/resource.h>
#include <chrono>
#include <iostream>

namespace {
using namespace weasel;

class snapshot_metrics final : public layout_metrics {
 public:
  float dpi_scale() const noexcept override { return 1.0f; }
  int status_icon_size() const noexcept override { return 24; }
  SIZE measure(const std::wstring& text, text_role) override {
    if (text.empty())
      return {};
    return {static_cast<LONG>(text.size()) * 8, 16};
  }
  int minimum_column_width(text_role) override { return 18; }
  text_line_metrics line_metrics(text_role) const override { return {18, 12}; }
  font_points current_font_points() const override { return {10, 14, 12}; }
  void resize_fonts(const ui_style&, font_points) override {}
  bool highlight_overflow(const RECT&, const RECT&, int, int) override {
    return false;
  }
};

template <class Build>
void run_snapshot_benchmark_impl(const char* kind,
                                 int count,
                                 ui_style style,
                                 Build build,
                                 int repeats) {
  ipc_context input;
  input.preedit.str = L"shu";
  input.preedit.attributes.emplace_back(0, 2, text_attribute_type::highlighted);
  for (int i = 0; i < count; ++i) {
    input.cinfo.candies.emplace_back(i % 2 ? L"\U0001f4da" : L"\u6570\u4e66");
    input.cinfo.labels.emplace_back(std::to_wstring(i + 1));
    input.cinfo.comments.emplace_back(i % 3 ? L"" : L"note");
  }
  ipc_status status;
  status.schema_id = L"fixture";
  status.composing = true;
  auto previous = build(input, status, style, 0,
                        static_cast<const candidate_frame*>(nullptr));
  ASSERT_TRUE(previous);
  std::size_t checksum{};
  const auto start = std::chrono::steady_clock::now();
  for (int i = 0; i < repeats; ++i) {
    input.cinfo.highlighted = i % count;
    auto frame =
        build(input, status, style, i + 1, previous ? &*previous : nullptr);
    if (frame)
      checksum += static_cast<std::size_t>(frame->count());
    previous = std::move(frame);
  }
  const auto elapsed = std::chrono::duration<double, std::micro>(
      std::chrono::steady_clock::now() - start);
  ASSERT_EQ(checksum, static_cast<std::size_t>(count) * repeats);
  std::cout << "frame-snapshot-us " << kind << " " << count << " "
            << static_cast<int>(style.layout_type) << " "
            << elapsed.count() / repeats << '\n';
}

void run_snapshot_benchmark(const char* kind,
                            int count,
                            const ui_style& style,
                            layout_metrics& metrics,
                            int repeats) {
  run_snapshot_benchmark_impl(
      kind, count, style,
      [&](const auto& input, const auto& status, const auto& config,
          auto revision, auto previous) {
        return build_candidate_frame(input, status, config, false, {}, metrics,
                                     revision, previous);
      },
      repeats);
}
void run_tip_benchmark(int count,
                       const ui_style& style,
                       TipDevice& tip,
                       int repeats) {
  run_snapshot_benchmark_impl(
      "rust-dwrite", count, style,
      [&](const auto& input, const auto& status, const auto& config,
          auto revision, auto previous) {
        return build_tip_frame(input, status, config, false, {}, tip, revision,
                               previous);
      },
      repeats);
}

// Opt-in benchmark: no timing assertions or dependence on real input data.
TEST(FrameSnapshotBenchmark, DISABLED_FullFrameConstruction) {
  const auto apartment = wil::CoInitializeEx(COINIT_APARTMENTTHREADED);
  const auto cleanup = wil::scope_exit([] {
    D2D::ReleaseDeferred();
    DeviceResources::Get().Reset();
  });
  for (const auto layout : {ui_style::layout_kind::layout_vertical,
                            ui_style::layout_kind::layout_horizontal}) {
    ui_style style;
    style.layout_type = layout;
    style.font_face = L"Microsoft YaHei UI,Segoe UI Emoji";
    style.label_font_face = L"Segoe UI";
    style.comment_font_face = style.font_face;
    style.font_point = 14;
    style.label_font_point = 10;
    style.comment_font_point = 12;
    style.margin_x = style.margin_y = 8;
    style.spacing = 4;
    style.candidate_spacing = 5;
    style.hilite_spacing = 3;
    style.hilite_padding_x = style.hilite_padding_y = 2;
    style.reserve_mark_space = true;
    style.hilited_mark_color = style.comment_text_color =
        style.hilited_comment_text_color = 0xff222222;
    snapshot_metrics fake;
    run_snapshot_benchmark("fake", 6, style, fake, 2000);
    run_snapshot_benchmark("fake", 100, style, fake, 500);
    wil::unique_hwnd legacy_window(CreateWindowExW(
        0, L"STATIC", L"legacy benchmark", WS_POPUP, 0, 0, 640, 480, nullptr,
        nullptr, GetModuleHandleW(nullptr), nullptr));
    ASSERT_TRUE(legacy_window);
    D2D device(style);
    device.AttachWindow(legacy_window.get());
    device.InitDirectWriteResources();
    ASSERT_TRUE(device.pTextFormat);
    d2d_layout_metrics metrics(device);
    run_snapshot_benchmark("dwrite", 6, style, metrics, 500);
    wil::unique_hwnd window(CreateWindowExW(
        0, L"STATIC", L"snapshot benchmark", WS_POPUP, 0, 0, 640, 480, nullptr,
        nullptr, GetModuleHandleW(nullptr), nullptr));
    ASSERT_TRUE(window);
    TipDevice tip(style);
    ASSERT_TRUE(tip.AttachWindow(window.get()));
    tip.InitDirectWriteResources();
    run_tip_benchmark(6, style, tip, 500);
    tip.ReleaseWindowResources();
    graphics::reset_tip_shared();
  }
}
}  // namespace
