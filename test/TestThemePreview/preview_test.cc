#include <preview.h>
#include <weasel_preview_bridge.h>
#include <WeaselUI.h>
#include <gtest/gtest.h>
#include <wil/resource.h>

import std;

namespace {
using namespace weasel::native_preview;
constexpr char kConfig[] = R"(
style:
  font_face: Microsoft YaHei
  font_point: 14
  color_scheme: light
  layout:
    type: horizontal
preset_color_schemes:
  light:
    name: Light
    color_format: rgba
    back_color: 0x112233FF
    text_color: 0x000000FF
  other:
    name: Other
    back_color: 0xFF010203
    text_color: 0xFFFFFFFF
)";

class ThemePreview : public testing::Test {
 protected:
  void SetUp() override {
    const auto initialized = CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED);
    ASSERT_TRUE(SUCCEEDED(initialized));
    apartment_ = wil::unique_couninitialize_call{true};
    editor_.reset(CreateWindowExW(0, L"STATIC", L"Preview fixture",
                                  WS_OVERLAPPED, 100, 200, 640, 480, nullptr,
                                  nullptr, GetModuleHandleW(nullptr), nullptr));
    ASSERT_TRUE(editor_);
  }

  [[nodiscard]] std::unique_ptr<preview_owner> create_preview() const {
    return weasel::native_preview::create_preview(
        reinterpret_cast<std::intptr_t>(editor_.get()), 0);
  }
  static bool update(preview_owner& preview,
                     const char* yaml,
                     const char* preset,
                     std::span<const change> changes,
                     bool global_style,
                     std::span<std::uint32_t> colors) {
    return preview.update(yaml, preset, {changes.data(), changes.size()},
                          global_style, {colors.data(), colors.size()});
  }

 private:
  wil::unique_couninitialize_call apartment_{false};

 protected:
  // Destroy the HWND before uninitializing the COM apartment, including on
  // ASSERT failure.
  wil::unique_hwnd editor_;
};

TEST_F(ThemePreview, DraftPresetAndGlobalStyle) {
  for (int i = 0; i < 2; ++i) {
    SCOPED_TRACE(i);
    const auto preview = create_preview();
    ASSERT_TRUE(preview);
    std::array<std::uint32_t, 22> colors{};
    ASSERT_TRUE(update(*preview, kConfig, "light", {}, false, colors));
    EXPECT_EQ(colors[0], 0xff332211u);
    const std::array changes{change{"back_color", "0xABCDEF80"}};
    ASSERT_TRUE(update(*preview, kConfig, "light", changes, false, colors));
    EXPECT_EQ(colors[0], 0x80efcdabu);
    ASSERT_TRUE(update(*preview, kConfig, "light", {}, false, colors));
    EXPECT_EQ(colors[0], 0xff332211u);
    ASSERT_TRUE(update(*preview, kConfig, "other", {}, false, colors));
    EXPECT_EQ(colors[0], 0xff010203u);
    const std::array invalid{change{"style/font_point", "0xABCDEF80"}};
    EXPECT_FALSE(update(*preview, kConfig, "light", invalid, false, colors));
    const std::array style{change{"style/layout/type", "horizontal"},
                           change{"style/layout/border", "3"},
                           change{"style/inline_preedit", "true"}};
    ASSERT_TRUE(update(*preview, kConfig, "light", style, true, colors));
    EXPECT_EQ(colors[0], 0xff332211u);
    const std::array forbidden{change{"style/color_scheme", "other"}};
    EXPECT_FALSE(update(*preview, kConfig, "light", forbidden, true, colors));
    const std::array label{change{"style/label_format", "%n"}};
    EXPECT_FALSE(update(*preview, kConfig, "light", label, true, colors));
  }
  WNDCLASSW windowClass{};
  EXPECT_FALSE(
      GetClassInfoW(GetModuleHandleW(nullptr), L"WeaselPanel", &windowClass));
}

TEST_F(ThemePreview, PreservesStyleValidationBoundaries) {
  const auto preview = create_preview();
  ASSERT_TRUE(preview);
  std::array<std::uint32_t, 22> colors{};
  const auto check = [&](const char* key, const char* value) {
    const std::array changes{change{key, value}};
    return update(*preview, kConfig, "light", changes, true, colors);
  };
  EXPECT_TRUE(check("style/layout/border", "+3"));
  EXPECT_FALSE(check("style/layout/border", "+"));
  EXPECT_FALSE(check("style/layout/border", "4097"));
  EXPECT_FALSE(check("style/font_point", "257"));
  EXPECT_TRUE(check("style/layout/type", "horizontal"));
  EXPECT_FALSE(check("style/layout/type", "unknown"));
  EXPECT_TRUE(check("style/label_format", "%s. %%"));
  EXPECT_FALSE(check("style/label_format", "%"));
  EXPECT_FALSE(check("style/label_format", "%s%s"));
}

TEST_F(ThemePreview, RejectsMalformedTypedInputsWithoutWritingOutput) {
  const auto preview = create_preview();
  ASSERT_TRUE(preview);
  std::array<std::uint32_t, 22> colors{};
  colors.fill(0x12345678u);
  const auto expected = colors;
  const std::vector<change> excess(colors.size() + 1,
                                   change{"back_color", "0xABCDEF80"});
  EXPECT_FALSE(update(*preview, kConfig, "light", excess, false, colors));
  EXPECT_FALSE(update(*preview, kConfig, "light", {}, true,
                      std::span(colors).first(colors.size() - 1)));
  const std::string invalid{"abc\0def", 7};
  const std::array nul{change{rust::Str(invalid), "0xABCDEF80"}};
  EXPECT_FALSE(update(*preview, kConfig, "light", nul, false, colors));
  EXPECT_FALSE(preview->update(rust::Str(invalid), "light", {}, false,
                               {colors.data(), colors.size()}));
  EXPECT_EQ(colors, expected);
  EXPECT_FALSE(weasel::native_preview::create_preview(0, 0));
}

TEST_F(ThemePreview, EditorCanBeDestroyedBeforePreview) {
  const auto preview = create_preview();
  ASSERT_TRUE(preview);
  std::array<std::uint32_t, 22> colors{};
  ASSERT_TRUE(update(*preview, kConfig, "light", {}, false, colors));
  editor_.reset();
  EXPECT_FALSE(update(*preview, kConfig, "light", {}, false, colors));
  WNDCLASSW registered{};
  EXPECT_FALSE(
      GetClassInfoW(GetModuleHandleW(nullptr), L"WeaselPanel", &registered));
}

TEST_F(ThemePreview, WindowClassLifetime) {
  // Two hidden panels share the class until the last panel is disposed.
  const auto instance = GetModuleHandleW(nullptr);
  WNDCLASSW windowClass{};
  ASSERT_FALSE(GetClassInfoW(instance, L"WeaselPanel", &windowClass));
  weasel::UI first, second;
  ASSERT_TRUE(first.Create(editor_.get(), true));
  ASSERT_TRUE(second.Create(editor_.get(), true));
  EXPECT_TRUE(GetClassInfoW(instance, L"WeaselPanel", &windowClass));
  first.Destroy(true);
  EXPECT_TRUE(GetClassInfoW(instance, L"WeaselPanel", &windowClass));
  second.Destroy(true);
  EXPECT_FALSE(GetClassInfoW(instance, L"WeaselPanel", &windowClass));
}
}  // namespace
