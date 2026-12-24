#include <windows.h>
#include <WeaselIPCData.h>
#include <weasel_style_snapshot.h>
#include <weasel_archive.h>
#include <cstring>
#include <type_traits>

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
  std::intptr_t (*text)(void*, const char*, std::uint8_t*, std::size_t);
  std::uint8_t (*integer)(void*, const char*, std::int32_t*);
  std::uint8_t (*boolean)(void*, const char*, std::int32_t*);
};

struct config_context {
  weasel::StyleConfigReader reader{};
  std::optional<weasel::system_theme::palette> palette;
};

extern "C" uint8_t weasel_style_resolve(const raw_config*,
                                        weasel::style_data::Style*,
                                        const uint8_t*,
                                        size_t,
                                        uint8_t,
                                        uint8_t);

std::intptr_t read_text(void* context,
                        const char* key,
                        std::uint8_t* buffer,
                        std::size_t capacity) noexcept {
  auto& cfg = *static_cast<config_context*>(context);
  // Native RimeConfig reads bytes into a caller-owned character buffer.
  // NOLINTNEXTLINE(cppcoreguidelines-pro-type-reinterpret-cast)
  auto* text = reinterpret_cast<char*>(buffer);
  if (!cfg.reader.string(cfg.reader.context, key, text, capacity))
    return -1;
  const auto* end = static_cast<const char*>(std::memchr(text, 0, capacity));
  if (!end)
    return static_cast<std::intptr_t>(capacity);

  // Keep WinRT and the runtime palette in C++. Only adapt dynamic color
  // references for the existing Rust literal parser; all other keys are
  // unchanged.
  const std::string_view path(key);
  const std::string_view value(text, end - text);
  constexpr std::string_view prefix = "preset_color_schemes/";
  constexpr std::string_view suffix = "_color";
  using namespace weasel::system_theme;
  if (path.size() <= prefix.size() + suffix.size() ||
      !path.starts_with(prefix) || !path.ends_with(suffix) ||
      !is_reference(value)) {
    return end - text;
  }

  if (!cfg.palette)
    cfg.palette = snapshot();
  unsigned int color = 0;
  if (!resolve(*cfg.palette, value, &color))
    return -1;
  constexpr std::string_view format_key = "/color_format";
  constexpr size_t max_config_path = 512;
  constexpr size_t format_capacity = 8;
  constexpr size_t hex_digits = 2 * sizeof(color);
  constexpr size_t literal_capacity = 2 + hex_digits + 1;
  std::array<char, max_config_path> format_path{};
  const auto slash = path.rfind('/');
  if (slash + format_key.size() + 1 > format_path.size() ||
      capacity < literal_capacity)
    return -1;
  const auto copied =
      std::ranges::copy(path.substr(0, slash), format_path.begin());
  std::ranges::copy(format_key, copied.out);
  std::array<char, format_capacity> format{};
  if (cfg.reader.string(cfg.reader.context, format_path.data(), format.data(),
                        format.size() - 1)) {
    const std::string_view name(format.data());
    // ABGR -> RGBA by byte reversal, then rotate for ARGB.
    if (name == "rgba")
      color = std::byteswap(color);
    else if (name == "argb")
      color =
          std::rotr(std::byteswap(color), std::numeric_limits<uint8_t>::digits);
  }

  std::array<char, hex_digits> digits{};
  constexpr int hex_base = 16;
  const auto converted = std::to_chars(
      digits.data(), std::to_address(digits.end()), color, hex_base);
  if (converted.ec != std::errc{})
    return -1;
  const auto length = static_cast<size_t>(converted.ptr - digits.data());
  const std::span<char> output(text, capacity);
  std::ranges::copy(std::string_view("0x"), output.begin());
  const auto padding = hex_digits - length;
  std::ranges::fill(output.subspan(2, padding), '0');
  std::ranges::copy(std::span(digits).first(length),
                    output.subspan(2 + padding).begin());
  output.subspan(literal_capacity - 1).front() = '\0';
  return static_cast<std::intptr_t>(literal_capacity - 1);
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
#include "../rust/weasel-core/fields.inc"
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
#include "../rust/weasel-core/fields.inc"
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
  constexpr size_t theme_capacity = 256;
  std::array<char, theme_capacity> configured_theme{};
  if (colors_only && theme.empty()) {
    if (!config.string(config.context, "style/color_scheme",
                       configured_theme.data(), configured_theme.size() - 1))
      return false;
    theme = configured_theme.data();
  }
  config_context context{config, std::nullopt};
  const raw_config reader{&context, read_text, read_int, read_bool};
  // The Rust callback consumes the exact UTF-8 bytes, not native characters.
  // NOLINTNEXTLINE(cppcoreguidelines-pro-type-reinterpret-cast)
  const auto* bytes = reinterpret_cast<const uint8_t*>(theme.data());
  return weasel_style_resolve(&reader, &style, bytes, theme.size(), initialize,
                              colors_only) != 0;
}
}  // namespace weasel::style_data

bool weasel::ResolveUIStyle(const StyleConfigReader& config,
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

namespace weasel::archive {
bool EncodeStyle(const UIStyle& style, std::wstring& result) {
  result = style_data::wide_text(
      style_data::encode_style_snapshot(style_data::capture_style(style)));
  return true;
}
}  // namespace weasel::archive
