// Keep the reference parser independent of the Rust-backed header wrapper.
#undef WEASEL_RUST_STYLE
#define ParseColorValue LegacyParseColorValue
#include <RimeWithWeasel.h>
#include <WeaselStyleColor.h>
#include <WeaselUtility.h>

#include <iostream>
#include <regex>
#include <utility>

namespace legacy {
using namespace weasel;
static RimeApi* rime_api;
#include "../../RimeWithWeasel/WeaselStyleLegacy.inl"
}  // namespace legacy
#undef ParseColorValue

bool LoadWeaselUIStyleColors(RimeConfig* config,
                             weasel::UIStyle& style,
                             const std::string& theme);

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

bool Compare(const char* stage, const weasel::UIStyle& a, const weasel::UIStyle& b) {
  bool ok = true;
#define CHECK(field)                                                         \
  if (a.field != b.field) {                                                  \
    std::cerr << stage << ": " << #field << " differs\n";                    \
    ok = false;                                                              \
  }
#define STYLE_INT(field) CHECK(field)
#define STYLE_FLAG(field) CHECK(field)
#define STYLE_ENUM(field) CHECK(field)
#define STYLE_COLOR(field) CHECK(field)
#include "../../rust/weasel-core/fields.inc"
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
  return ok;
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

int main() {
  auto* api = rime_get_api();
  if (!api)
    return 1;
  ScopeConfig base(api, kBase);
  ScopeConfig overlay(api, kOverlay);
  if (!base.ok || !overlay.ok)
    return 2;

  weasel::UIStyle legacy_style, rust_style;
  legacy_style.client_caps = rust_style.client_caps = 37;
  legacy_style.current_ascii_icon = rust_style.current_ascii_icon = L"keep.ico";
  legacy::LoadWeaselUIStyle(&base.config, legacy_style, true, "");
  LoadWeaselUIStyle(&base.config, rust_style, true, "");
  bool ok = Compare("base", legacy_style, rust_style);
  legacy::LoadWeaselUIStyle(&overlay.config, legacy_style, false, "");
  LoadWeaselUIStyle(&overlay.config, rust_style, false, "");
  ok = Compare("overlay", legacy_style, rust_style) && ok;
  const bool old_selected =
      legacy::_UpdateUIStyleColor(&base.config, legacy_style, "dark");
  const bool new_selected =
      LoadWeaselUIStyleColors(&base.config, rust_style, "dark");
  ok = old_selected && new_selected && Compare("dark preview", legacy_style, rust_style) && ok;
  const bool old_missing =
      legacy::_UpdateUIStyleColor(&overlay.config, legacy_style, "");
  const bool new_missing =
      LoadWeaselUIStyleColors(&overlay.config, rust_style, "");
  ok = !old_missing && !new_missing && Compare("missing theme", legacy_style, rust_style) && ok;
  if (ok)
    std::cout << "Rust and legacy style match field by field.\n";
  return ok ? 0 : 1;
}
