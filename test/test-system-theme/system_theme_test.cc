#include <windows.h>
#include <dwmapi.h>
#include <gtest/gtest.h>
#include <wil/resource.h>

#include <algorithm>
#include <filesystem>
#include <fstream>
#include <iostream>
#include <stdexcept>
#include <vector>

#include <ipc/model.h>
#include <rime_api.h>

import weasel.engine.native;
import weasel.tsf.ui;
import weasel.style.color;
import weasel.system_theme;

namespace {
using namespace weasel;
namespace fs = std::filesystem;

class Config {
 public:
  explicit Config(const char* yaml) {
    if (!api_ || !(api_->config_load_string(&config, yaml) != 0))
      throw std::runtime_error("invalid test YAML");
  }
  ~Config() {
    if (config.ptr)
      api_->config_close(&config);
  }
  RimeConfig config{};

 private:
  RimeApi* api_ = rime_get_api();
};

constexpr char kThemeYaml[] = R"yaml(
style:
  font_face: Microsoft YaHei
  font_point: 18
  label_font_point: 13
  comment_font_point: 13
  mark_text: "|"
  label_format: "%s."
  layout:
    min_width: 290
    border_width: 1
    margin_x: 14
    margin_y: 14
    candidate_spacing: 7
    hilite_padding: 4
    hilited_corner_radius: 4
    corner_radius: 0
    shadow_radius: 0
preset_color_schemes:
  light:
    color_format: rgba
    back_color: 0xf9f9f9ff
    text_color: 0x1a1a1aff
    border_color: 0xe0e0e0ff
    hilited_mark_color: system.accent
    hilited_candidate_back_color: system.accent_light3
  dark:
    color_format: argb
    back_color: 0xff202020
    text_color: 0xfffafafa
    border_color: 0xff4a4a4a
    hilited_mark_color: system.accent
    hilited_candidate_back_color: system.accent_dark3
  static:
    color_format: abgr
    back_color: 0xf9f9f9
    text_color: 0x1a1a1a
    hilited_mark_color: 0x275ec4
    hilited_candidate_back_color: system.unknown
)yaml";

void TestResolution(const system_theme::palette& real_palette) {
  system_theme::palette fixture;
  for (size_t i = 0; i < fixture.size(); ++i)
    fixture[i] = 0xa0193711 + static_cast<unsigned int>(i * 0x010201);
  std::optional<system_theme::palette> snapshot(fixture);
  for (size_t i = 0; i < fixture.size(); ++i) {
    for (auto format :
         {color_format::abgr, color_format::argb, color_format::rgba}) {
      unsigned int actual = 0;
      const auto name = std::string(system_theme::color_names[i]);
      ASSERT_TRUE(resolve_theme_color(name, format, &actual, snapshot))
          << "known system color did not resolve";
      ASSERT_TRUE(actual == fixture[i])
          << "system color must keep ABGR and alpha";
    }
  }
  unsigned int unchanged = 42;
  ASSERT_TRUE(!resolve_theme_color("system.unknown", color_format::rgba,
                                   &unchanged, snapshot) &&
              unchanged == 42)
      << "unknown token should not assign a color";

  Config config(kThemeYaml);
  system_theme::scoped_palette_override cache(fixture);
  ui_style light;
  load_ui_style(&config.config, light, true, "light");
  ASSERT_TRUE(static_cast<unsigned int>(light.back_color) == 0xfff9f9f9 &&
              static_cast<unsigned int>(light.hilited_mark_color) ==
                  fixture[0] &&
              static_cast<unsigned int>(light.hilited_candidate_back_color) ==
                  fixture[3])
      << "runtime YAML integration or RGBA literal changed";

  auto changed = fixture;
  changed[0] = 0xff114488;
  cache.update(changed);
  // Reuse the same parsed YAML, as when Windows sends a color change.
  load_ui_style(&config.config, light, true, "light");
  ASSERT_TRUE(static_cast<unsigned int>(light.hilited_mark_color) == changed[0])
      << "palette change requires reloading YAML";

  ui_style fixed;
  load_ui_style(&config.config, fixed, true, "static");
  ASSERT_TRUE(static_cast<unsigned int>(fixed.hilited_mark_color) ==
                  0xff275ec4 &&
              fixed.hilited_candidate_back_color == fixed.back_color)
      << "literal color or unknown-token fallback changed";
  cache.update(real_palette);
  load_ui_style(&config.config, fixed, true, "static");
  ASSERT_TRUE(static_cast<unsigned int>(fixed.hilited_mark_color) ==
                  0xff275ec4 &&
              fixed.hilited_candidate_back_color == fixed.back_color)
      << "system palette affected a literal color";
  std::cout
      << "All tokens, formats, fallbacks and cached palette refresh passed\n";
}

void Capture(HWND hwnd, const fs::path& path, unsigned int expected) {
  RECT rect{};
  ASSERT_TRUE(GetWindowRect(hwnd, &rect) && IsWindowVisible(hwnd))
      << "candidate window is not visible";
  const int width = rect.right - rect.left;
  const int height = rect.bottom - rect.top;
  ASSERT_TRUE(width > 0 && width < 1600 && height > 0 && height < 1200)
      << "candidate frame is out of expected bounds";

  BITMAPINFO info{};
  info.bmiHeader.biSize = sizeof(info.bmiHeader);
  info.bmiHeader.biWidth = width;
  info.bmiHeader.biHeight = -height;
  info.bmiHeader.biPlanes = 1;
  info.bmiHeader.biBitCount = 32;

  auto screen = GetDC(nullptr);
  auto mem = CreateCompatibleDC(screen);
  void* pixels = nullptr;
  auto bitmap =
      CreateDIBSection(screen, &info, DIB_RGB_COLORS, &pixels, nullptr, 0);
  const auto release = wil::scope_exit([&] {
    if (bitmap)
      DeleteObject(bitmap);
    if (mem)
      DeleteDC(mem);
    if (screen)
      ReleaseDC(nullptr, screen);
  });
  ASSERT_TRUE(screen && mem && bitmap && pixels) << "capture allocation failed";
  auto old = SelectObject(mem, bitmap);
  const BOOL copied = BitBlt(mem, 0, 0, width, height, screen, rect.left,
                             rect.top, SRCCOPY | CAPTUREBLT);
  GdiFlush();
  std::vector<DWORD> frame(static_cast<size_t>(width) * height);
  std::copy_n(static_cast<DWORD*>(pixels), frame.size(), frame.begin());
  SelectObject(mem, old);

  const auto rgb =
      RGB(GetBValue(expected), GetGValue(expected), GetRValue(expected));
  const auto matches = std::count_if(frame.begin(), frame.end(), [&](DWORD v) {
    return (v & 0xffffff) == rgb;
  });
  // Don't retain a frame if the actual candidate panel wasn't captured.
  ASSERT_TRUE(copied && matches > 100)
      << "capture does not contain the expected highlight";
  BITMAPFILEHEADER file_header{};
  file_header.bfType = 0x4d42;
  file_header.bfOffBits = sizeof(file_header) + sizeof(info.bmiHeader);
  file_header.bfSize =
      file_header.bfOffBits + static_cast<DWORD>(frame.size() * 4);
  std::ofstream out(path, std::ios::binary);
  out.write(reinterpret_cast<const char*>(&file_header), sizeof(file_header));
  out.write(reinterpret_cast<const char*>(&info.bmiHeader),
            sizeof(info.bmiHeader));
  out.write(reinterpret_cast<const char*>(frame.data()), frame.size() * 4);
  ASSERT_TRUE(out.good()) << "failed to write capture";
}

void ShowAndCapture(const fs::path& directory,
                    const system_theme::palette& palette) {
  ASSERT_TRUE(SUCCEEDED(CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED)));
  const auto apartment = wil::scope_exit([] { CoUninitialize(); });
  // Synthetic candidates rendered by the real WeaselUI library. No live
  // Weasel server, user profile, theme settings or clipboard are modified.
  system_theme::scoped_palette_override cache(palette);
  Config config(kThemeYaml);
  ipc_context context;
  context.preedit = ipc_text(L"mo fa shao nv");
  context.cinfo.total_pages = 1;
  context.cinfo.is_last_page = true;
  context.cinfo.candies = {ipc_text(L"魔法少女"), ipc_text(L"魔法"),
                           ipc_text(L"少女"), ipc_text(L"魔法使"),
                           ipc_text(L"魔法少女们")};
  for (size_t i = 0; i < context.cinfo.candies.size(); ++i) {
    context.cinfo.labels.emplace_back(std::to_wstring(i + 1));
    context.cinfo.comments.emplace_back(L"");
  }
  ipc_status status;
  status.composing = true;
  status.schema_name = L"System accent smoke test";
  status.schema_id = L"fixture";
  candidate_ui ui;
  load_ui_style(&config.config, ui.style(), true, "light");
  ASSERT_TRUE(ui.create(nullptr)) << "candidate window creation failed";
  ui.update_input_position(RECT{80, 80, 82, 104});
  ui.update(context, status);
  ui.show();

  const auto capture = [&](const wchar_t* name) {
    ui.refresh();
    UpdateWindow(ui.hwnd());
    MSG msg{};
    while (PeekMessageW(&msg, nullptr, 0, 0, PM_REMOVE))
      DispatchMessageW(&msg);
    DwmFlush();
    Sleep(100);
    Capture(ui.hwnd(), directory / name,
            static_cast<unsigned int>(ui.style().hilited_candidate_back_color));
  };

  capture(L"system-accent-light.bmp");
  load_ui_style(&config.config, ui.style(), true, "dark");
  capture(L"system-accent-dark.bmp");

  auto alternate = palette;
  alternate[0] = 0xff559620;
  alternate[3] = 0xffd8f3c5;
  cache.update(alternate);
  load_ui_style(&config.config, ui.style(), true, "light");
  capture(L"system-accent-alternate.bmp");
  ui.hide();
}

std::optional<fs::path> captureDirectory;

TEST(SystemTheme, ResolvesEveryPaletteEntryAndPreservesUnknownResult) {
  system_theme::palette colors{};
  for (std::size_t index = 0; index < colors.size(); ++index)
    colors.at(index) = static_cast<unsigned int>(index + 1);
  for (std::size_t index = 0; index < colors.size(); ++index) {
    unsigned int result = 0;
    EXPECT_TRUE(system_theme::resolve(
        colors, system_theme::color_names.at(index), &result));
    EXPECT_EQ(result, colors.at(index));
  }
  unsigned int unchanged = 42;
  EXPECT_FALSE(system_theme::resolve(colors, "system.unknown", &unchanged));
  EXPECT_EQ(unchanged, 42u);
}

TEST(SystemTheme, ScopedPaletteOverridesRestorePreviousValue) {
  system_theme::palette outer{};
  outer.fill(0xff123456);
  system_theme::scoped_palette_override first(outer);
  EXPECT_EQ(system_theme::snapshot(), outer);
  {
    auto inner = outer;
    inner[0] = 0xff654321;
    system_theme::scoped_palette_override second(inner);
    EXPECT_EQ(system_theme::snapshot(), inner);
    unsigned int result = 0;
    EXPECT_TRUE(system_theme::resolve(inner, "system.accent", &result));
    EXPECT_EQ(result, inner[0]);
    EXPECT_FALSE(system_theme::resolve(inner, "system.accent", nullptr));
  }
  EXPECT_EQ(system_theme::snapshot(), outer);
}

TEST(SystemTheme, TokensFormatsFallbacksAndRefresh) {
  const auto queried = system_theme::query_system_palette();
  ASSERT_TRUE(queried);
  const auto& palette = *queried;
  std::cout << "Windows runtime palette: " << std::hex << palette[0] << ", "
            << palette[3] << ", " << palette[6] << std::dec << "\n";
  TestResolution(palette);
}

TEST(SystemTheme, CaptureFrames) {
  if (!captureDirectory)
    GTEST_SKIP() << "Pass an output directory for the manual screenshot test";
  const auto queried = system_theme::query_system_palette();
  ASSERT_TRUE(queried);
  const auto& palette = *queried;
  ShowAndCapture(*captureDirectory, palette);
}
}  // namespace

int wmain(int argc, wchar_t** argv) {
  testing::InitGoogleTest(&argc, argv);
  if (argc > 2) {
    std::cerr << "Expected at most one screenshot directory\n";
    return 1;
  }
  if (argc == 2)
    captureDirectory = argv[1];
  return RUN_ALL_TESTS();
}
