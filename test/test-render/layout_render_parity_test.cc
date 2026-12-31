#include "legacy/candidate_frame.h"
#include "legacy/candidate_renderer.h"
#include "legacy/d2d_layout_metrics.h"
#include "legacy/tip_device.h"
#include "weasel_render_bridge.h"

#include <gtest/gtest.h>
#include <wil/resource.h>
#include <span>
#include <iostream>
#include <filesystem>
#include <fstream>
#include <cstdlib>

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

  const auto* dump_dir = std::getenv("WEASEL_RENDER_DUMP_DIR");
  const bool dump_all = std::getenv("WEASEL_RENDER_DUMP_ALL") != nullptr;
  const bool vertical_only =
      std::getenv("WEASEL_RENDER_TEST_VERTICAL_ONLY") != nullptr;
  const bool extended_text =
      std::getenv("WEASEL_RENDER_TEST_EXTENDED_TEXT") != nullptr;
  const bool configured_vello =
      std::getenv("WEASEL_RENDER_TEST_CONFIGURED") != nullptr;
  const auto* gpu_backend = std::getenv("WEASEL_RENDER_TEST_GPU_BACKEND");
  graphics::set_vello_requested(configured_vello,
                                gpu_backend ? gpu_backend : "auto");
  const auto reset_backend =
      wil::scope_exit([] { graphics::set_vello_requested(false, "auto"); });
  for (int variant = 0; variant != (dump_dir && !dump_all ? 2 : 4); ++variant) {
    for (int mode = 0;
         mode != (dump_dir && !dump_all && !vertical_only ? 2 : 7); ++mode) {
      if (vertical_only && mode != 2 && mode != 5 && mode != 6)
        continue;
      for (const bool dark : {false, true}) {
        SCOPED_TRACE(variant);
        SCOPED_TRACE(mode);
        SCOPED_TRACE(dark);
        ui_style style;
        style.layout_type =
            static_cast<ui_style::layout_kind>(mode == 6 ? 2 : mode);
        style.vertical_text_with_wrap = mode == 6;
        style.vertical_text_left_to_right = dark;
        style.font_face =
            L"Microsoft YaHei UI, Yu Gothic UI, Malgun Gothic, Segoe UI Emoji";
        style.label_font_face = L"Segoe UI";
        style.comment_font_face = style.font_face;
        if (std::getenv("WEASEL_RENDER_TEST_FONT_STYLES")) {
          // KaiTi requires native synthetic styles; Bahnschrift is a
          // variable font with weight/width axes. Include emoji fallback.
          style.font_face =
              L"KaiTi:bold:italic, Microsoft YaHei UI, Segoe UI Emoji";
          style.label_font_face = L"Bahnschrift:light:condensed";
          style.comment_font_face = L"Bahnschrift:bold";
        }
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
        ipc_context context;
        context.preedit.str = L"zhong wen";
        context.preedit.attributes.emplace_back(
            0, 5, text_attribute_type::highlighted);
        for (const auto* word :
             {L"\u4e2d\u6587", L"\U0001f4da", L"\u304b\u3099", L"\ud55c",
              L"WWW", L"\U0001f469\u200d\U0001f4bb"}) {
          context.cinfo.candies.emplace_back(word);
          context.cinfo.labels.emplace_back(
              std::to_wstring(context.cinfo.candies.size()));
          context.cinfo.comments.emplace_back(
              context.cinfo.candies.size() % 2 ? L"" : L"note");
        }
        if (extended_text) {
          // Vertical punctuation and mixed glyph orientation, ZWJ emoji,
          // combining marks and right-to-left snippets in one candidate.
          context.cinfo.candies.clear();
          for (const auto* word :
               {L"\u300c\u4e2d\u6587\u300d", L"ABC\u65e5\u672c\u8a9e",
                L"\u304b\u3099\u3002", L"\ud55c\uae00\uff01",
                L"\u05e9\u05dc\u05d5\u05dd ABC",
                L"\U0001f469\u200d\U0001f4bb\u3001\U0001f4da"})
            context.cinfo.candies.emplace_back(word);
        }
        context.cinfo.highlighted = 1;
        if (variant == 1) {
          style.border = 2;
          style.border_color = 0xff777777;
          style.shadow_radius = 4;
          style.shadow_color = 0x80222222;
          style.candidate_shadow_color = 0x40222222;
          style.hilited_candidate_shadow_color = 0x60333333;
          style.hilited_candidate_border_color = 0xff4488aa;
          style.mark_text = L"\u25cf";
          context.aux.str = L"aux text";
          context.cinfo.current_page = 1;
          context.cinfo.is_last_page = true;
        } else if (variant == 2) {
          style.inline_preedit = true;
          style.label_text_format = L"[%s]";
          style.hilited_label_text_color = 0;
          style.comment_text_color = 0;
          style.font_point = 18;
        } else if (variant == 3) {
          style.vertical_auto_reverse = true;
          style.hilited_candidate_shadow_color = 0x80333333;
          style.shadow_radius = 3;
          context.aux.str = L"aux";
          context.cinfo.highlighted = 3;
        }
        ipc_status status;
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
        if (std::getenv("WEASEL_RENDER_TEST_DIRECT_PRESENT")) {
          // Exercise the actual composition swapchain, not the offscreen
          // target used for pixel fingerprints. Switching restores the
          // original native root before the next backend presents.
          ASSERT_TRUE(device.OnResize(size.width, size.height));
          candidate_renderer renderer;
          graphics::set_vello_requested(true, "dx12");
          ASSERT_TRUE(renderer.draw(device, *frame, false, -1, 1.0f));
          ASSERT_TRUE(renderer.draw(device, *frame, false, -1, 1.0f));
          ASSERT_TRUE(device.OnResize(size.width + 2, size.height + 2));
          ASSERT_TRUE(renderer.draw(device, *frame, false, -1, 1.0f));
          ASSERT_TRUE(device.OnResize(size.width, size.height));
          ASSERT_TRUE(renderer.draw(device, *frame, false, -1, 1.0f));
          graphics::set_vello_requested(true, "vulkan");
          ASSERT_TRUE(renderer.draw(device, *frame, false, -1, 1.0f));
          graphics::set_vello_requested(false, "auto");
          ASSERT_TRUE(renderer.draw(device, *frame, false, -1, 1.0f));
          graphics::set_vello_requested(true, "dx12");
          ASSERT_TRUE(renderer.draw(device, *frame, false, -1, 1.0f));
          continue;
        }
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
        ASSERT_TRUE(renderer.draw(device, *frame, variant == 3 && mode == 0,
                                  variant == 1 ? 2 : -1,
                                  variant == 3 ? 0.7f : 1.0f));
        // Optional real-GPU smoke test: recreate the Vello GPU owner on the
        // very same candidate window, without changing the native host.
        if (variant == 0 && mode == 0 && !dark &&
            std::getenv("WEASEL_RENDER_TEST_GPU_SWITCH")) {
          for (const auto* api : {"dx12", "vulkan", "dx12"}) {
            graphics::set_vello_requested(true, api);
            ASSERT_TRUE(renderer.draw(device, *frame, false, -1, 1.0f));
          }
          graphics::set_vello_requested(configured_vello,
                                        gpu_backend ? gpu_backend : "auto");
          ASSERT_TRUE(renderer.draw(device, *frame, false, -1, 1.0f));
        }
        device.dc->SetTarget(nullptr);
        ASSERT_TRUE(SUCCEEDED(
            readback->CopyFromBitmap(nullptr, target.Get(), nullptr)));
        D2D1_MAPPED_RECT mapped{};
        ASSERT_TRUE(SUCCEEDED(readback->Map(D2D1_MAP_OPTIONS_READ, &mapped)));
        const auto unmap = wil::scope_exit([&] { readback->Unmap(); });
        ASSERT_GE(mapped.pitch, size.width * 4);
        std::uint64_t hash = 14695981039346656037ULL;
        std::size_t alpha_count = 0;
        // Row pitch is deliberately excluded from the fingerprint.
        const std::span bytes{
            mapped.bits, static_cast<std::size_t>(mapped.pitch) * size.height};
        std::ofstream capture;
        if (dump_dir) {
          const auto name = std::to_string(variant) + "-" +
                            std::to_string(mode) + "-" + std::to_string(dark) +
                            "-" + std::to_string(size.width) + "x" +
                            std::to_string(size.height) + ".bgra";
          capture.open(std::filesystem::path(dump_dir) / name,
                       std::ios::binary);
          ASSERT_TRUE(capture);
        }
        for (std::size_t y = 0; y < size.height; ++y) {
          const auto row = bytes.subspan(
              y * mapped.pitch, static_cast<std::size_t>(size.width) * 4);
          if (capture.is_open())
            capture.write(reinterpret_cast<const char*>(row.data()),
                          static_cast<std::streamsize>(row.size()));
          for (std::size_t x = 0; x < row.size(); ++x) {
            hash = (hash ^ row[x]) * 1099511628211ULL;
            if (x % 4 == 3 && row[x] != 0)
              ++alpha_count;
          }
        }
        EXPECT_GT(alpha_count, 0u);
        if (!configured_vello && !std::getenv("WEASEL_RENDER_BACKEND")) {
          // A separate hidden host avoids sharing a DirectComposition target.
          wil::unique_hwnd tip_host(CreateWindowExW(
              0, L"STATIC", L"rust parity", WS_POPUP, 0, 0, 960, 540, nullptr,
              nullptr, GetModuleHandleW(nullptr), nullptr));
          ASSERT_TRUE(tip_host);
          TipDevice tip(style);
          ASSERT_TRUE(tip.AttachWindow(tip_host.get()));
          tip.InitDirectWriteResources();
          const auto migrated = build_tip_frame(context, status, style, false,
                                                {0, 0, 960, 540}, tip, 1);
          ASSERT_TRUE(migrated);
          EXPECT_EQ(migrated->native().layout.size.cx,
                    frame->native().layout.size.cx);
          EXPECT_EQ(migrated->native().layout.size.cy,
                    frame->native().layout.size.cy);
          EXPECT_EQ(migrated->model().presentation(false).hits.size(),
                    frame->model().presentation(false).hits.size());
          tip.ReleaseWindowResources();
          // Rebuild the new device from the tested frame values to verify both
          // measurement and actual rendering after releasing its previous HWND.
          // NOLINTNEXTLINE(cppcoreguidelines-pro-type-reinterpret-cast)
          const auto actual = render::fixture_hash(
              reinterpret_cast<std::intptr_t>(tip_host.get()), {0, 0, 960, 540},
              migrated->model(), variant == 3 && mode == 0,
              variant == 1 ? 2 : -1, variant == 3 ? 0.7f : 1.0f);
          EXPECT_EQ(actual, hash);
          graphics::reset_tip_shared();
        }

        std::cout << (variant == 0 ? "render-parity " : "render-extra ")
                  << (variant == 0 ? "" : std::to_string(variant) + " ") << mode
                  << " " << dark << " " << size.width << "x" << size.height
                  << " " << hash << '\n';
      }
    }
  }
}
}  // namespace
