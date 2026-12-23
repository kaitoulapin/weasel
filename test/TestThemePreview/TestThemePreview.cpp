#include <WeaselThemePreview.h>
#include <WeaselUI.h>
#include <array>
#include <cstdint>
#include <gtest/gtest.h>
#include <wil/resource.h>

namespace {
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
    apartment_ = true;
    editor_ = CreateWindowExW(0, L"STATIC", L"Preview fixture", WS_OVERLAPPED,
                              100, 200, 640, 480, nullptr, nullptr,
                              GetModuleHandleW(nullptr), nullptr);
    ASSERT_NE(editor_, nullptr);
  }
  void TearDown() override {
    if (editor_)
      DestroyWindow(editor_);
    if (apartment_)
      CoUninitialize();
  }
  HWND editor_ = nullptr;

 private:
  bool apartment_ = false;
};

TEST_F(ThemePreview, RejectsNullPickerOutput) {
  EXPECT_EQ(weasel_preview_pick_color(nullptr), -1);
}

TEST_F(ThemePreview, DraftPresetAndGlobalStyle) {
  for (int i = 0; i < 2; ++i) {
    SCOPED_TRACE(i);
    void* preview = weasel_preview_create(editor_, nullptr);
    ASSERT_NE(preview, nullptr);
    const auto cleanup =
        wil::scope_exit([&] { weasel_preview_destroy(preview); });
    std::array<uint32_t, 22> colors{};
    ASSERT_NE(weasel_preview_update(preview, kConfig, "light", nullptr, nullptr,
                                    0, colors.data(), colors.size()),
              0);
    EXPECT_EQ(colors[0], 0xff332211u);
    const char* key[] = {"back_color"};
    const char* value[] = {"0xABCDEF80"};
    ASSERT_NE(weasel_preview_update(preview, kConfig, "light", key, value, 1,
                                    colors.data(), colors.size()),
              0);
    EXPECT_EQ(colors[0], 0x80efcdabu);
    ASSERT_NE(weasel_preview_update(preview, kConfig, "light", nullptr, nullptr,
                                    0, colors.data(), colors.size()),
              0);
    EXPECT_EQ(colors[0], 0xff332211u);
    ASSERT_NE(weasel_preview_update(preview, kConfig, "other", nullptr, nullptr,
                                    0, colors.data(), colors.size()),
              0);
    EXPECT_EQ(colors[0], 0xff010203u);
    const char* invalid[] = {"style/font_point"};
    EXPECT_FALSE(weasel_preview_update(preview, kConfig, "light", invalid,
                                       value, 1, colors.data(), colors.size()));
    const char* style_keys[] = {"style/layout/type", "style/layout/border",
                                "style/inline_preedit"};
    const char* style_values[] = {"horizontal", "3", "true"};
    ASSERT_NE(weasel_preview_update_style(preview, kConfig, "light", style_keys,
                                          style_values, 3, colors.data(),
                                          colors.size()),
              0);
    EXPECT_EQ(colors[0], 0xff332211u);
    const char* forbidden[] = {"style/color_scheme"};
    const char* other[] = {"other"};
    EXPECT_FALSE(weasel_preview_update_style(preview, kConfig, "light",
                                             forbidden, other, 1, colors.data(),
                                             colors.size()));
    const char* label_key[] = {"style/label_format"};
    const char* invalid_label[] = {"%n"};
    EXPECT_FALSE(weasel_preview_update_style(preview, kConfig, "light",
                                             label_key, invalid_label, 1,
                                             colors.data(), colors.size()));
  }
  WNDCLASSW windowClass{};
  EXPECT_FALSE(
      GetClassInfoW(GetModuleHandleW(nullptr), L"WeaselPanel", &windowClass));
}

TEST_F(ThemePreview, WindowClassLifetime) {
  // Two hidden panels share the class until the last panel is disposed.
  const auto instance = GetModuleHandleW(nullptr);
  WNDCLASSW windowClass{};
  ASSERT_FALSE(GetClassInfoW(instance, L"WeaselPanel", &windowClass));
  weasel::UI first, second;
  ASSERT_TRUE(first.Create(editor_, true));
  ASSERT_TRUE(second.Create(editor_, true));
  EXPECT_TRUE(GetClassInfoW(instance, L"WeaselPanel", &windowClass));
  first.Destroy(true);
  EXPECT_TRUE(GetClassInfoW(instance, L"WeaselPanel", &windowClass));
  second.Destroy(true);
  EXPECT_FALSE(GetClassInfoW(instance, L"WeaselPanel", &windowClass));
}
}  // namespace
