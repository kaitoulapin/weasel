module;
#include <windows.h>
#include <WeaselIPCData.h>
#include <WeaselStyleRust.h>
#include <weasel_style_bridge.h>
#include <cstring>
#include <type_traits>

module weasel.style.snapshot;
import std;
import weasel.system_theme;

static_assert(sizeof(wchar_t) == sizeof(std::uint16_t));
static_assert(sizeof(int) == sizeof(std::int32_t));
// Exact legacy wire discriminants, not configurable numeric literals.
// NOLINTBEGIN(cppcoreguidelines-avoid-magic-numbers)
static_assert(weasel::UIStyle::LAYOUT_VERTICAL == 0 &&
              weasel::UIStyle::LAYOUT_HORIZONTAL == 1 &&
              weasel::UIStyle::LAYOUT_VERTICAL_TEXT == 2 &&
              weasel::UIStyle::LAYOUT_VERTICAL_FULLSCREEN == 3 &&
              weasel::UIStyle::LAYOUT_HORIZONTAL_FULLSCREEN == 4 &&
              weasel::UIStyle::LAYOUT_VERTICAL_TEXT_FULLSCREEN == 5);
static_assert(weasel::UIStyle::ALIGN_BOTTOM == 0 &&
              weasel::UIStyle::ALIGN_CENTER == 1 &&
              weasel::UIStyle::ALIGN_TOP == 2);
static_assert(weasel::UIStyle::COMPOSITION == 0 &&
              weasel::UIStyle::PREVIEW == 1 &&
              weasel::UIStyle::PREVIEW_ALL == 2);
static_assert(weasel::UIStyle::NONE == 0 && weasel::UIStyle::SEMI_HILITE == 1 &&
              weasel::UIStyle::HILITE == 2);
static_assert(weasel::UIStyle::DEFAULT == 0 &&
              weasel::UIStyle::CLEARTYPE == 1 &&
              weasel::UIStyle::GRAYSCALE == 2 &&
              weasel::UIStyle::ALIASED == 3 &&
              weasel::UIStyle::FORCE_DWORD == 0xffffffff);
// NOLINTEND(cppcoreguidelines-avoid-magic-numbers)

namespace {
struct raw_config {
  void* context;
  std::intptr_t (*text)(void*, const char*, const std::uint8_t**);
  std::uint8_t (*integer)(void*, const char*, std::int32_t*);
  std::uint8_t (*boolean)(void*, const char*, std::int32_t*);
};

struct config_context {
  weasel::StyleConfigReader reader{};
  std::optional<weasel::system_theme::palette> palette;
  std::string text;
};

extern "C" uint8_t weasel_style_resolve(const raw_config*,
                                        weasel::style_data::Style*,
                                        const uint8_t*,
                                        size_t,
                                        uint8_t,
                                        uint8_t);

std::intptr_t read_text(void* context,
                        const char* key,
                        const std::uint8_t** output) noexcept {
  auto& cfg = *static_cast<config_context*>(context);
  try {
    auto value = cfg.reader.string(cfg.reader.context, key);
    if (!value)
      return -1;
    const std::string_view path(key);
    constexpr std::string_view prefix = "preset_color_schemes/";
    constexpr std::string_view suffix = "_color";
    using namespace weasel::system_theme;
    if (path.size() > prefix.size() + suffix.size() &&
        path.starts_with(prefix) && path.ends_with(suffix) &&
        is_reference(*value)) {
      if (!cfg.palette)
        cfg.palette = snapshot();
      unsigned int color = 0;
      if (!resolve(*cfg.palette, *value, &color))
        return -1;
      const auto format_path =
          std::string(path.substr(0, path.rfind('/'))) + "/color_format";
      const auto format =
          cfg.reader.string(cfg.reader.context, format_path.c_str());
      if (format == "rgba")
        color = std::byteswap(color);
      else if (format == "argb")
        color = std::rotr(std::byteswap(color),
                          std::numeric_limits<uint8_t>::digits);
      *value = std::format("0x{:08x}", color);
    }
    cfg.text = std::move(*value);
    // Rust copies the whole string before invoking the next callback.
    // NOLINTNEXTLINE(cppcoreguidelines-pro-type-reinterpret-cast)
    *output = reinterpret_cast<const std::uint8_t*>(cfg.text.data());
    return static_cast<std::intptr_t>(cfg.text.size());
  } catch (...) {
    return -1;
  }
}

std::uint8_t read_int(void* context,
                      const char* key,
                      std::int32_t* output) noexcept {
  auto& cfg = *static_cast<config_context*>(context);
  int value = 0;
  if (!cfg.reader.integer(cfg.reader.context, key, &value))
    return 0;
  *output = value;
  return 1;
}

std::uint8_t read_bool(void* context,
                       const char* key,
                       std::int32_t* output) noexcept {
  auto& cfg = *static_cast<config_context*>(context);
  int value = 0;
  if (!cfg.reader.boolean(cfg.reader.context, key, &value))
    return 0;
  *output = value != 0;
  return 1;
}

}  // namespace

namespace weasel::style_data {
rust::Vec<uint16_t> utf16_text(std::wstring_view input) {
  rust::Vec<uint16_t> result;
  result.reserve(input.size());
  for (const auto unit : input)
    result.push_back(static_cast<uint16_t>(unit));
  return result;
}

std::wstring wide_text(const rust::Vec<uint16_t>& input) {
  return {input.begin(), input.end()};
}

Style capture_style(const UIStyle& style) {
  auto result = default_style();
// Shared field manifest drives both projections; avoid hand-maintained field
// lists. NOLINTBEGIN(cppcoreguidelines-macro-usage)
#define STYLE_INT(name) result.values.name = style.name;
#define STYLE_FLAG(name) STYLE_INT(name)
#define STYLE_ENUM(name) result.values.name = static_cast<int32_t>(style.name);
#define STYLE_COLOR(name) \
  result.values.name = std::bit_cast<uint32_t>(style.name);
#include "../../weasel-rs/weasel-core/fields.inc"
#undef STYLE_COLOR
#undef STYLE_ENUM
#undef STYLE_FLAG
#undef STYLE_INT
  // NOLINTEND(cppcoreguidelines-macro-usage)
  result.font_face = utf16_text(style.font_face);
  result.label_font_face = utf16_text(style.label_font_face);
  result.comment_font_face = utf16_text(style.comment_font_face);
  result.label_text_format = utf16_text(style.label_text_format);
  result.mark_text = utf16_text(style.mark_text);
  result.current_zhung_icon = utf16_text(style.current_zhung_icon);
  result.current_ascii_icon = utf16_text(style.current_ascii_icon);
  result.current_half_icon = utf16_text(style.current_half_icon);
  result.current_full_icon = utf16_text(style.current_full_icon);
  result.client_caps = style.client_caps;
  return result;
}

UIStyle render_style(const Style& style) {
  UIStyle result;
// Shared field manifest drives both projections; avoid hand-maintained field
// lists. NOLINTBEGIN(cppcoreguidelines-macro-usage)
#define STYLE_INT(name) result.name = style.values.name;
#define STYLE_FLAG(name) STYLE_INT(name)
#define STYLE_ENUM(name)                                          \
  result.name = static_cast<decltype(result.name)>(               \
      static_cast<std::underlying_type_t<decltype(result.name)>>( \
          style.values.name));
#define STYLE_COLOR(name) \
  result.name = std::bit_cast<int32_t>(style.values.name);
#include "../../weasel-rs/weasel-core/fields.inc"
#undef STYLE_COLOR
#undef STYLE_ENUM
#undef STYLE_FLAG
#undef STYLE_INT
  // NOLINTEND(cppcoreguidelines-macro-usage)
  result.font_face = wide_text(style.font_face);
  result.label_font_face = wide_text(style.label_font_face);
  result.comment_font_face = wide_text(style.comment_font_face);
  result.label_text_format = wide_text(style.label_text_format);
  result.mark_text = wide_text(style.mark_text);
  result.current_zhung_icon = wide_text(style.current_zhung_icon);
  result.current_ascii_icon = wide_text(style.current_ascii_icon);
  result.current_half_icon = wide_text(style.current_half_icon);
  result.current_full_icon = wide_text(style.current_full_icon);
  result.client_caps = style.client_caps;
  return result;
}

bool resolve_snapshot(const StyleConfigReader& config,
                      Style& style,
                      bool initialize,
                      std::string_view theme,
                      bool colors_only) {
  if (!config.context || !config.string || !config.integer || !config.boolean)
    return false;
  config_context context{config, std::nullopt, {}};
  const raw_config reader{&context, read_text, read_int, read_bool};
  // The Rust callback consumes the exact UTF-8 bytes, not native characters.
  // NOLINTNEXTLINE(cppcoreguidelines-pro-type-reinterpret-cast)
  const auto* bytes = reinterpret_cast<const uint8_t*>(theme.data());
  return weasel_style_resolve(&reader, &style, bytes, theme.size(), initialize,
                              colors_only) != 0;
}

bool resolve_ui_style(const StyleConfigReader& config,
                      UIStyle& style,
                      bool initialize,
                      std::string_view theme,
                      bool colors_only) {
  auto snapshot = style_data::capture_style(style);
  if (!style_data::resolve_snapshot(config, snapshot, initialize, theme,
                                    colors_only))
    return false;
  style = style_data::render_style(snapshot);
  return true;
}
}  // namespace weasel::style_data
