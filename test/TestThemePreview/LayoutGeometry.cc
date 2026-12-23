#include <windows.h>
#include <wil/resource.h>
#include "../../WeaselUI/FullScreenLayout.h"
#include "../../WeaselUI/HorizontalLayout.h"
#include "../../WeaselUI/VerticalLayout.h"
#include "../../WeaselUI/VHorizontalLayout.h"
#include <chrono>
#include <cstdint>
#include <iostream>

namespace {
using namespace weasel;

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
  auto rounding = [&](const IsToRoundStruct& r) {
    add(r.IsTopLeftNeedToRound);
    add(r.IsTopRightNeedToRound);
    add(r.IsBottomLeftNeedToRound);
    add(r.IsBottomRightNeedToRound);
    add(r.Hemispherical);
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
bool RunGeometryFixture() {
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
  for (int variant = 0; variant < 7; ++variant) {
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
    if (!device->pTextFormat)
      return false;
    auto make_layout = [&]() -> std::unique_ptr<Layout> {
      switch (style.layout_type) {
        case UIStyle::LAYOUT_VERTICAL:
        case UIStyle::LAYOUT_VERTICAL_FULLSCREEN:
          return std::make_unique<VerticalLayout>(style, context, status,
                                                  device);
        case UIStyle::LAYOUT_HORIZONTAL:
        case UIStyle::LAYOUT_HORIZONTAL_FULLSCREEN:
          return std::make_unique<HorizontalLayout>(style, context, status,
                                                    device);
        default:
          return std::make_unique<VHorizontalLayout>(style, context, status,
                                                     device);
      }
    };
    const RECT position{100, 100, 120, 120};
    auto layout = make_layout();
    if (variant >= 3 && variant <= 5)
      layout = std::make_unique<FullScreenLayout>(
          style, context, status, position, std::move(layout), device);
    layout->DoLayout();
    if (layout->GetContentSize().cx <= 0 || layout->GetContentSize().cy <= 0)
      return false;
    const auto fingerprint = Fingerprint(*layout, 5);
    std::cout << "geometry " << variant << " " << fingerprint << '\n';
    if (variant < 3 || variant == 6) {
      constexpr int repeats = 100;
      auto start = std::chrono::steady_clock::now();
      for (int i = 0; i < repeats; ++i) {
        auto fresh = make_layout();
        fresh->DoLayout();
        if (Fingerprint(*fresh, 5) != fingerprint)
          return false;
      }
      auto elapsed = std::chrono::duration<double, std::micro>(
          std::chrono::steady_clock::now() - start);
      std::cout << "layout-us " << variant << " " << elapsed.count() / repeats
                << '\n';
    }
  }
  return true;
}

}  // namespace

bool test_layout_geometry() {
  using namespace weasel;
  auto com = wil::CoInitializeEx(COINIT_APARTMENTTHREADED);
  bool ok = false;
  {
    // The layout fixture creates D2D/DirectWrite objects directly, bypassing
    // UI::Destroy(true), which normally resets the shared graphics devices.
    // Drain resources before CoUninitialize and before the DXGI module starts
    // process-detach; on debug-layer machines live graphics objects may break.
    auto cleanup = wil::scope_exit([] {
      D2D::ReleaseDeferred();
      DeviceResources::Get().Reset();
    });
    ok = RunGeometryFixture();
  }
  const auto& resources = DeviceResources::Get();
  const bool released = !resources.direct3dDevice && !resources.dxgiDevice &&
                        !resources.dxFactory && !resources.d2Factory &&
                        !resources.d2Device && !resources.dcompDevice &&
                        !resources.m_pWriteFactory && !resources.wicFactory;
  if (!released)
    std::cerr << "layout fixture retained shared graphics resources\n";
  return ok && released;
}
