#include <preview.h>
#include <WeaselUI.h>
#include <gtest/gtest.h>
#include <wil/resource.h>

import std;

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
    apartment_ = wil::unique_couninitialize_call{true};
    editor_.reset(CreateWindowExW(0, L"STATIC", L"Preview fixture",
                                  WS_OVERLAPPED, 100, 200, 640, 480, nullptr,
                                  nullptr, GetModuleHandleW(nullptr), nullptr));
    ASSERT_TRUE(editor_);
  }

  using preview_ptr = std::unique_ptr<void, decltype(&weasel_preview_destroy)>;
  [[nodiscard]] preview_ptr create_preview() const {
    return {weasel_preview_create(editor_.get(), nullptr),
            weasel_preview_destroy};
  }

 private:
  wil::unique_couninitialize_call apartment_{false};

 protected:
  // Destroy the HWND before uninitializing the COM apartment, including on
  // ASSERT failure.
  wil::unique_hwnd editor_;
};

TEST_F(ThemePreview, RejectsNullPickerOutput) {
  EXPECT_EQ(weasel_preview_pick_color(nullptr), -1);
}

TEST_F(ThemePreview, DraftPresetAndGlobalStyle) {
  for (int i = 0; i < 2; ++i) {
    SCOPED_TRACE(i);
    const auto preview = create_preview();
    ASSERT_TRUE(preview);
    std::array<std::uint32_t, 22> colors{};
    ASSERT_NE(weasel_preview_update(preview.get(), kConfig, "light", nullptr,
                                    nullptr, 0, colors.data(), colors.size()),
              0);
    EXPECT_EQ(colors[0], 0xff332211u);
    constexpr std::array key{"back_color"};
    constexpr std::array value{"0xABCDEF80"};
    ASSERT_NE(weasel_preview_update(preview.get(), kConfig, "light", key.data(),
                                    value.data(), key.size(), colors.data(),
                                    colors.size()),
              0);
    EXPECT_EQ(colors[0], 0x80efcdabu);
    ASSERT_NE(weasel_preview_update(preview.get(), kConfig, "light", nullptr,
                                    nullptr, 0, colors.data(), colors.size()),
              0);
    EXPECT_EQ(colors[0], 0xff332211u);
    ASSERT_NE(weasel_preview_update(preview.get(), kConfig, "other", nullptr,
                                    nullptr, 0, colors.data(), colors.size()),
              0);
    EXPECT_EQ(colors[0], 0xff010203u);
    constexpr std::array invalid{"style/font_point"};
    EXPECT_FALSE(weasel_preview_update(
        preview.get(), kConfig, "light", invalid.data(), value.data(),
        invalid.size(), colors.data(), colors.size()));
    constexpr std::array style_keys{"style/layout/type", "style/layout/border",
                                    "style/inline_preedit"};
    constexpr std::array style_values{"horizontal", "3", "true"};
    ASSERT_NE(weasel_preview_update_style(
                  preview.get(), kConfig, "light", style_keys.data(),
                  style_values.data(), style_keys.size(), colors.data(),
                  colors.size()),
              0);
    EXPECT_EQ(colors[0], 0xff332211u);
    constexpr std::array forbidden{"style/color_scheme"};
    constexpr std::array other{"other"};
    EXPECT_FALSE(weasel_preview_update_style(
        preview.get(), kConfig, "light", forbidden.data(), other.data(),
        forbidden.size(), colors.data(), colors.size()));
    constexpr std::array label_key{"style/label_format"};
    constexpr std::array invalid_label{"%n"};
    EXPECT_FALSE(weasel_preview_update_style(
        preview.get(), kConfig, "light", label_key.data(), invalid_label.data(),
        label_key.size(), colors.data(), colors.size()));
  }
  WNDCLASSW windowClass{};
  EXPECT_FALSE(
      GetClassInfoW(GetModuleHandleW(nullptr), L"WeaselPanel", &windowClass));
}

TEST_F(ThemePreview, PreservesStyleValidationBoundaries) {
  const auto preview = create_preview();
  ASSERT_TRUE(preview);
  std::array<std::uint32_t, 22> colors{};
  const auto update = [&](const char* key, const char* value) {
    const std::array keys{key};
    const std::array values{value};
    return weasel_preview_update_style(preview.get(), kConfig, "light",
                                       keys.data(), values.data(), keys.size(),
                                       colors.data(), colors.size());
  };
  EXPECT_TRUE(update("style/layout/border", "+3"));
  EXPECT_FALSE(update("style/layout/border", "+"));
  EXPECT_FALSE(update("style/layout/border", "4097"));
  EXPECT_FALSE(update("style/font_point", "257"));
  EXPECT_TRUE(update("style/layout/type", "horizontal"));
  EXPECT_FALSE(update("style/layout/type", "unknown"));
  EXPECT_TRUE(update("style/label_format", "%s. %%"));
  EXPECT_FALSE(update("style/label_format", "%"));
  EXPECT_FALSE(update("style/label_format", "%s%s"));
}

TEST_F(ThemePreview, RejectsMalformedAbiInputsWithoutWritingOutput) {
  const auto preview = create_preview();
  ASSERT_TRUE(preview);
  std::array<std::uint32_t, 22> colors{};
  colors.fill(0x12345678u);
  const auto expected = colors;
  constexpr std::array keys{"back_color"};
  constexpr std::array values{"0xABCDEF80"};
  EXPECT_EQ(weasel_preview_update(nullptr, kConfig, "light", nullptr, nullptr,
                                  0, colors.data(), colors.size()),
            0);
  EXPECT_EQ(weasel_preview_update(preview.get(), nullptr, "light", nullptr,
                                  nullptr, 0, colors.data(), colors.size()),
            0);
  EXPECT_EQ(weasel_preview_update(preview.get(), kConfig, "light", nullptr,
                                  values.data(), keys.size(), colors.data(),
                                  colors.size()),
            0);
  EXPECT_EQ(
      weasel_preview_update(preview.get(), kConfig, "light", keys.data(),
                            nullptr, keys.size(), colors.data(), colors.size()),
      0);
  EXPECT_EQ(weasel_preview_update(preview.get(), kConfig, "light", keys.data(),
                                  values.data(), colors.size() + 1,
                                  colors.data(), colors.size()),
            0);
  EXPECT_EQ(
      weasel_preview_update_style(preview.get(), kConfig, "light", nullptr,
                                  nullptr, 0, colors.data(), colors.size() - 1),
      0);
  EXPECT_EQ(colors, expected);
  EXPECT_EQ(weasel_preview_create(nullptr, nullptr), nullptr);
  weasel_preview_destroy(nullptr);
}

TEST_F(ThemePreview, EditorCanBeDestroyedBeforePreview) {
  const auto preview = create_preview();
  ASSERT_TRUE(preview);
  std::array<std::uint32_t, 22> colors{};
  ASSERT_TRUE(weasel_preview_update(preview.get(), kConfig, "light", nullptr,
                                    nullptr, 0, colors.data(), colors.size()));
  editor_.reset();
  EXPECT_FALSE(weasel_preview_update(preview.get(), kConfig, "light", nullptr,
                                     nullptr, 0, colors.data(), colors.size()));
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
