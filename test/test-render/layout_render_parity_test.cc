#include "../../WeaselUI/candidate_frame.h"
#include "../../WeaselUI/candidate_renderer.h"
#include "../../WeaselUI/d2d_layout_metrics.h"

#include <gtest/gtest.h>
#include <wil/resource.h>
#include <span>
#include <iostream>

namespace {
using namespace weasel;

// Render the production painter to an offscreen GPU target. The hidden HWND
// exists only to supply the original DirectComposition host. No desktop
// capture, focus change, system input or user data is involved.
TEST(LayoutRenderParity, MixedScriptsAndComments) {
  const auto apartment = wil::CoInitializeEx(COINIT_APARTMENTTHREADED);
  const auto cleanup = wil::scope_exit([] {
    D2D::ReleaseDeferred();
    DeviceResources::Get().Reset();
  });
  wil::unique_hwnd host(
      CreateWindowExW(0, L"STATIC", L"layout parity", WS_POPUP, 0, 0, 960, 540,
                      nullptr, nullptr, GetModuleHandleW(nullptr), nullptr));
  ASSERT_TRUE(host);

  for (int mode = 0; mode != 7; ++mode) {
    for (const bool dark : {false, true}) {
      SCOPED_TRACE(mode);
      SCOPED_TRACE(dark);
      UIStyle style;
      style.layout_type =
          static_cast<UIStyle::LayoutType>(mode == 6 ? 2 : mode);
      style.vertical_text_with_wrap = mode == 6;
      style.vertical_text_left_to_right = dark;
      style.font_face =
          L"Microsoft YaHei UI, Yu Gothic UI, Malgun Gothic, Segoe UI Emoji";
      style.label_font_face = L"Segoe UI";
      style.comment_font_face = style.font_face;
      style.font_point = 16;
      style.label_font_point = 12;
      style.comment_font_point = 12;
      style.label_text_format = L"%s.";
      style.margin_x = style.margin_y = 9;
      style.spacing = style.hilite_spacing = 4;
      style.candidate_spacing = 7;
      style.hilite_padding_x = style.hilite_padding_y = 3;
      style.round_corner = 5;
      style.round_corner_ex = 7;
      style.reserve_mark_space = true;
      style.back_color = dark ? 0xff252525 : 0xfff4f4f4;
      style.text_color = style.candidate_text_color = style.label_text_color =
          style.comment_text_color = dark ? 0xffeeeeee : 0xff171717;
      style.hilited_candidate_back_color = dark ? 0xff444444 : 0xffcccccc;
      style.hilited_candidate_text_color = style.hilited_label_text_color =
          style.hilited_comment_text_color = style.text_color;
      style.hilited_mark_color = 0xffc58f00;
      style.hilited_back_color = style.hilited_candidate_back_color;
      style.hilited_text_color = style.text_color;
      style.prevpage_color = style.nextpage_color = style.text_color;
      if (mode == 6)
        style.max_height = 150;
      Context context;
      context.preedit.str = L"zhong wen";
      context.preedit.attributes.emplace_back(0, 5, HIGHLIGHTED);
      for (const auto* word :
           {L"\u4e2d\u6587", L"\U0001f4da", L"\u304b\u3099", L"\ud55c", L"WWW",
            L"\U0001f469\u200d\U0001f4bb"}) {
        context.cinfo.candies.emplace_back(word);
        context.cinfo.labels.emplace_back(
            std::to_wstring(context.cinfo.candies.size()));
        context.cinfo.comments.emplace_back(
            context.cinfo.candies.size() % 2 ? L"" : L"note");
      }
      context.cinfo.highlighted = 1;
      Status status;
      status.composing = true;
      D2D device(style);
      device.AttachWindow(host.get());
      device.InitDirectWriteResources();
      ASSERT_TRUE(device.IsReady());
      d2d_layout_metrics metrics(device);
      const auto frame = build_candidate_frame(context, status, style, false,
                                               {0, 0, 960, 540}, metrics, 1);
      ASSERT_TRUE(frame);
      ASSERT_GT(frame->native().layout.size.cx, 0);
      ASSERT_GT(frame->native().layout.size.cy, 0);
      const auto size =
          D2D1::SizeU(static_cast<UINT32>(frame->native().layout.size.cx),
                      static_cast<UINT32>(frame->native().layout.size.cy));
      const auto pixel_format = D2D1::PixelFormat(
          DXGI_FORMAT_B8G8R8A8_UNORM, D2D1_ALPHA_MODE_PREMULTIPLIED);
      const auto target_properties =
          D2D1::BitmapProperties1(D2D1_BITMAP_OPTIONS_TARGET, pixel_format);
      const auto readback_properties = D2D1::BitmapProperties1(
          D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
          pixel_format);
      ComPtr<ID2D1Bitmap1> target, readback;
      ASSERT_TRUE(SUCCEEDED(device.dc->CreateBitmap(
          size, nullptr, 0, &target_properties, target.GetAddressOf())));
      ASSERT_TRUE(SUCCEEDED(device.dc->CreateBitmap(
          size, nullptr, 0, &readback_properties, readback.GetAddressOf())));
      device.dc->SetTarget(target.Get());
      const auto release_target =
          wil::scope_exit([&] { device.dc->SetTarget(nullptr); });
      candidate_renderer renderer;
      ASSERT_TRUE(renderer.draw(device, *frame, false, -1, 1.0f));
      device.dc->SetTarget(nullptr);
      ASSERT_TRUE(
          SUCCEEDED(readback->CopyFromBitmap(nullptr, target.Get(), nullptr)));
      D2D1_MAPPED_RECT mapped{};
      ASSERT_TRUE(SUCCEEDED(readback->Map(D2D1_MAP_OPTIONS_READ, &mapped)));
      const auto unmap = wil::scope_exit([&] { readback->Unmap(); });
      ASSERT_GE(mapped.pitch, size.width * 4);
      std::uint64_t hash = 14695981039346656037ULL;
      std::size_t alpha_count = 0;
      // Row pitch is deliberately excluded from the fingerprint.
      const std::span bytes{
          mapped.bits, static_cast<std::size_t>(mapped.pitch) * size.height};
      for (std::size_t y = 0; y < size.height; ++y) {
        const auto row = bytes.subspan(
            y * mapped.pitch, static_cast<std::size_t>(size.width) * 4);
        for (std::size_t x = 0; x < row.size(); ++x) {
          hash = (hash ^ row[x]) * 1099511628211ULL;
          if (x % 4 == 3 && row[x] != 0)
            ++alpha_count;
        }
      }
      EXPECT_GT(alpha_count, 0u);
      std::cout << "render-parity " << mode << " " << dark << " " << size.width
                << "x" << size.height << " " << hash << '\n';
    }
  }
}
}  // namespace
