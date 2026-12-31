module;
#include <windows.h>
#include <ipc/model.h>
#include <common/style_config_reader.h>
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
static_assert(
    static_cast<int>(weasel::ui_style::layout_kind::layout_vertical) == 0 &&
    static_cast<int>(weasel::ui_style::layout_kind::layout_horizontal) == 1 &&
    static_cast<int>(weasel::ui_style::layout_kind::layout_vertical_text) ==
        2 &&
    static_cast<int>(
        weasel::ui_style::layout_kind::layout_vertical_fullscreen) == 3 &&
    static_cast<int>(
        weasel::ui_style::layout_kind::layout_horizontal_fullscreen) == 4 &&
    static_cast<int>(
        weasel::ui_style::layout_kind::layout_vertical_text_fullscreen) == 5);
static_assert(
    static_cast<int>(weasel::ui_style::layout_alignment::align_bottom) == 0 &&
    static_cast<int>(weasel::ui_style::layout_alignment::align_center) == 1 &&
    static_cast<int>(weasel::ui_style::layout_alignment::align_top) == 2);
static_assert(static_cast<int>(weasel::ui_style::preedit_mode::composition) ==
                  0 &&
              static_cast<int>(weasel::ui_style::preedit_mode::preview) == 1 &&
              static_cast<int>(weasel::ui_style::preedit_mode::preview_all) ==
                  2);
static_assert(static_cast<int>(weasel::ui_style::hover_mode::none) == 0 &&
              static_cast<int>(weasel::ui_style::hover_mode::semi_hilite) ==
                  1 &&
              static_cast<int>(weasel::ui_style::hover_mode::hilite) == 2);
static_assert(
    static_cast<int>(weasel::ui_style::anti_alias_mode::automatic) == 0 &&
    static_cast<int>(weasel::ui_style::anti_alias_mode::cleartype) == 1 &&
    static_cast<int>(weasel::ui_style::anti_alias_mode::grayscale) == 2 &&
    static_cast<int>(weasel::ui_style::anti_alias_mode::aliased) == 3 &&
    static_cast<std::uint32_t>(
        weasel::ui_style::anti_alias_mode::force_dword) == 0xffffffff);
// NOLINTEND(cppcoreguidelines-avoid-magic-numbers)

namespace {
struct raw_config {
  void* context;
  std::intptr_t (*text)(void*, const char*, const std::uint8_t**);
  std::uint8_t (*integer)(void*, const char*, std::int32_t*);
  std::uint8_t (*boolean)(void*, const char*, std::int32_t*);
};

struct config_context {
  weasel::style_config_reader reader{};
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

Style capture_style(const ui_style& style) {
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

ui_style render_style(const Style& style) {
  ui_style result;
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

bool resolve_snapshot(const style_config_reader& config,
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

bool resolve_ui_style(const style_config_reader& config,
                      ui_style& style,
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
