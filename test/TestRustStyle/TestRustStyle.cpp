#include <windows.h>
#include <gtest/gtest.h>
#include <rime_api.h>
#include <WeaselIPCData.h>

#include <regex>
#include <stdexcept>
#include <utility>

import weasel.text;
import weasel.engine.native;
import weasel.style.color;

namespace legacy {
using namespace weasel;
using ColorFormat = color_format;
constexpr auto COLOR_ABGR = color_format::abgr;
constexpr auto COLOR_ARGB = color_format::argb;
constexpr auto COLOR_RGBA = color_format::rgba;
static RimeApi* rime_api;
#include "WeaselStyleLegacy.inl"
}  // namespace legacy

namespace {
constexpr auto kBase = R"yaml(
style:
  font_face: '  微軟 正黑體 : 1,   Segoe UI  '
  label_font_face: '    '
  font_point: 14
  label_font_point: -9
  mark_text: '魚🐟'
  label_format: '%s·'
  horizontal: true
  inline_preedit: true
  antialias_mode: force_dword
  preedit_type: preview_all
  hover_type: semi_hilite
  color_scheme: lunar
  layout:
    align_type: top
    min_width: -250
    max_height: 350
    baseline: -8
    linespacing: -9
    reserve_mark_space: true
    hilite_padding: -7
    hilite_padding_y: 10
    margin_x: -3
    margin_y: 6
    shadow_offset_x: -8
    round_corner: -5
    border_width: -4
preset_color_schemes:
  lunar:
    color_format: rgba
    back_color: '#1234'
    text_color: '#2560a0'
    candidate_back_color: '#18204496'
    candidate_text_color: '#2F4217A0'
    hilited_back_color: '#04A066D0'
    label_color: invalid
    nextpage_color: '4294967295'
  dark:
    color_format: argb
    back_color: '#3295FC01'
    text_color: '0x123'
)yaml";

constexpr auto kOverlay = R"yaml(
style:
  fullscreen: true
  vertical_text: true
  vertical_text_with_wrap: true
  label_font_face: 'Secondary : 1'
  layout:
    type: horizontal
    max_height: 120
    min_width: 40
    hilite_padding_x: 12
    spacing: 3
    corner_radius: 8
)yaml";

void Compare(const char* stage,
             const weasel::ui_style& a,
             const weasel::ui_style& b) {
  SCOPED_TRACE(stage);
#define CHECK(field) EXPECT_EQ(a.field, b.field) << #field;
#define STYLE_INT(field) CHECK(field)
#define STYLE_FLAG(field) CHECK(field)
#define STYLE_ENUM(field) CHECK(field)
#define STYLE_COLOR(field) CHECK(field)
#include "../../weasel-rs/weasel-core/fields.inc"
#undef STYLE_COLOR
#undef STYLE_ENUM
#undef STYLE_FLAG
#undef STYLE_INT
  CHECK(font_face)
  CHECK(label_font_face)
  CHECK(comment_font_face)
  CHECK(label_text_format)
  CHECK(mark_text)
  CHECK(client_caps)
  CHECK(current_ascii_icon)
  CHECK(current_zhung_icon)
  CHECK(current_half_icon)
  CHECK(current_full_icon)
#undef CHECK
}

class ScopeConfig {
 public:
  ScopeConfig(RimeApi* api, const char* yaml) : api_(api) {
    ok = api_->config_load_string(&config, yaml) != 0;
  }
  ~ScopeConfig() {
    if (config.ptr)
      api_->config_close(&config);
  }
  RimeConfig config{};
  bool ok = false;

 private:
  RimeApi* api_;
};
}  // namespace

TEST(RustStyle, MatchesLegacyFieldByField) {
  auto* api = rime_get_api();
  ASSERT_NE(api, nullptr);
  ScopeConfig base(api, kBase);
  ScopeConfig overlay(api, kOverlay);
  ASSERT_TRUE(base.ok);
  ASSERT_TRUE(overlay.ok);

  weasel::ui_style legacy_style, rust_style;
  legacy_style.client_caps = rust_style.client_caps = 37;
  legacy_style.current_ascii_icon = rust_style.current_ascii_icon = L"keep.ico";
  legacy::LoadWeaselUIStyle(&base.config, legacy_style, true, "");
  load_ui_style(&base.config, rust_style, true, "");
  Compare("base", legacy_style, rust_style);
  legacy::LoadWeaselUIStyle(&overlay.config, legacy_style, false, "");
  load_ui_style(&overlay.config, rust_style, false, "");
  Compare("overlay", legacy_style, rust_style);
  const bool old_selected =
      legacy::_UpdateUIStyleColor(&base.config, legacy_style, "dark");
  const bool new_selected = load_ui_style(
      &base.config, rust_style, false, "dark", style_load_scope::colors_only);
  EXPECT_TRUE(old_selected);
  EXPECT_TRUE(new_selected);
  Compare("dark preview", legacy_style, rust_style);
  const bool old_missing =
      legacy::_UpdateUIStyleColor(&overlay.config, legacy_style, "");
  const bool new_missing = load_ui_style(&overlay.config, rust_style, false, "",
                                         style_load_scope::colors_only);
  EXPECT_FALSE(old_missing);
  EXPECT_FALSE(new_missing);
  Compare("missing theme", legacy_style, rust_style);
}

TEST(RustStyle, CompleteFontAndThemeScalars) {
  auto* api = rime_get_api();
  ASSERT_NE(api, nullptr);
  std::string fonts;
  for (int i = 0; i < 180; ++i)
    fonts += "Segoe UI Emoji:2600:2600,";
  fonts += "Microsoft YaHei";
  const std::string theme_name(320, 'x');
  const auto yaml = "style:\n  font_face: '" + fonts + "'\n  color_scheme: '" +
                    theme_name + "'\npreset_color_schemes:\n  " + theme_name +
                    ":\n    back_color: '0x123456'\n";
  ScopeConfig config(api, yaml.c_str());
  ASSERT_TRUE(config.ok);
  weasel::ui_style style;
  ASSERT_TRUE(load_ui_style(&config.config, style, true, ""));
  EXPECT_EQ(style.font_face, std::wstring(fonts.begin(), fonts.end()));
  EXPECT_EQ(style.comment_font_face, style.font_face);
  EXPECT_EQ(style.back_color, 0xff123456U);
  ASSERT_TRUE(load_ui_style(&config.config, style, false, "",
                            style_load_scope::colors_only));
  EXPECT_EQ(style.back_color, 0xff123456U);
}
