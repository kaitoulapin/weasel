#include <windows.h>
#include <rime_api.h>
#include <WeaselIPCData.h>
#include <WeaselStyleRust.h>
#include <WeaselSystemTheme.h>
#include <cstdio>

#include <cstdint>
#include <cstring>
#include <iterator>
#include <string_view>
#include <type_traits>
#include <utility>

namespace {
struct RawValues {
#define STYLE_INT(name) std::int32_t name;
#define STYLE_FLAG(name) STYLE_INT(name)
#define STYLE_ENUM(name) STYLE_INT(name)
#define STYLE_COLOR(name) STYLE_INT(name)
#include "../rust/weasel-core/fields.inc"
#undef STYLE_COLOR
#undef STYLE_ENUM
#undef STYLE_FLAG
#undef STYLE_INT
};

struct WideView {
  const std::uint16_t* data;
  std::size_t size;
};

struct RawConfig {
  void* context;
  std::intptr_t (*text)(void*, const char*, std::uint8_t*, std::size_t);
  std::uint8_t (*integer)(void*, const char*, std::int32_t*);
  std::uint8_t (*boolean)(void*, const char*, std::int32_t*);
};

struct ConfigContext {
  const weasel::StyleConfigReader& reader;
  std::optional<weasel::system_theme::Palette> palette;
};

static_assert(sizeof(wchar_t) == sizeof(std::uint16_t));
static_assert(sizeof(int) == sizeof(std::int32_t));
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

extern "C" std::uint8_t weasel_style_resolve(
    const RawConfig* config,
    RawValues* values,
    const WideView (*text)[5],
    const std::uint8_t* theme,
    std::size_t theme_size,
    std::uint8_t initialize,
    std::uint8_t colors_only,
    void* output_context,
    std::uint8_t (
        *write_text)(void*, std::size_t, const std::uint16_t*, std::size_t));

std::intptr_t ReadText(void* context,
                       const char* key,
                       std::uint8_t* buffer,
                       std::size_t capacity) noexcept {
  auto& cfg = *static_cast<ConfigContext*>(context);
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
      path.substr(0, prefix.size()) != prefix ||
      path.substr(path.size() - suffix.size()) != suffix ||
      !IsReference(value)) {
    return end - text;
  }

  if (!cfg.palette)
    cfg.palette = Snapshot();
  unsigned int color = 0;
  if (!Resolve(*cfg.palette, value, &color))
    return -1;
  constexpr char format_key[] = "/color_format";
  std::array<char, 512> format_path{};
  const auto slash = path.rfind('/');
  if (slash + sizeof(format_key) > format_path.size() || capacity < 11)
    return -1;
  std::memcpy(format_path.data(), path.data(), slash);
  std::memcpy(format_path.data() + slash, format_key, sizeof(format_key));
  char format[8]{};
  if (cfg.reader.string(cfg.reader.context, format_path.data(), format,
                        sizeof(format) - 1) &&
      (std::strcmp(format, "rgba") == 0 || std::strcmp(format, "argb") == 0)) {
    // The native palette is ABGR. Encode a full literal in the requested
    // format so the Rust parser reconstructs all four bytes, including alpha.
    color =
        (color & 0xff00ff00) | ((color & 0xff) << 16) | ((color >> 16) & 0xff);
    if (std::strcmp(format, "rgba") == 0)
      color = (color << 8) | (color >> 24);
  }
  return std::snprintf(text, capacity, "0x%08x", color);
}

std::uint8_t ReadInt(void* context,
                     const char* key,
                     std::int32_t* output) noexcept {
  auto& cfg = *static_cast<ConfigContext*>(context);
  int value = 0;
  if (!cfg.reader.integer(cfg.reader.context, key, &value))
    return 0;
  *output = value;
  return 1;
}

std::uint8_t ReadBool(void* context,
                      const char* key,
                      std::int32_t* output) noexcept {
  auto& cfg = *static_cast<ConfigContext*>(context);
  int value = 0;
  if (!cfg.reader.boolean(cfg.reader.context, key, &value))
    return 0;
  *output = value != 0;
  return 1;
}

constexpr std::wstring weasel::UIStyle::*kTextFields[] = {
    &weasel::UIStyle::font_face,         &weasel::UIStyle::label_font_face,
    &weasel::UIStyle::comment_font_face, &weasel::UIStyle::label_text_format,
    &weasel::UIStyle::mark_text,
};

std::uint8_t WriteText(void* context,
                       std::size_t index,
                       const std::uint16_t* text,
                       std::size_t length) noexcept {
  if (index >= std::size(kTextFields))
    return 0;
  try {
    auto& style = *static_cast<weasel::UIStyle*>(context);
    auto& output = style.*kTextFields[index];
    if (length == 0)
      output.clear();
    else
      output.assign(text, text + length);
    return 1;
  } catch (...) {
    // No C++ exception may cross the Rust call frame.
    return 0;
  }
}

void ApplyValues(weasel::UIStyle& style, const RawValues& values) {
#define STYLE_INT(name) style.name = values.name;
#define STYLE_FLAG(name) style.name = values.name != 0;
#define STYLE_ENUM(name)                          \
  style.name = static_cast<decltype(style.name)>( \
      static_cast<std::underlying_type_t<decltype(style.name)>>(values.name));
#define STYLE_COLOR(name) STYLE_INT(name)
#include "../rust/weasel-core/fields.inc"
#undef STYLE_COLOR
#undef STYLE_ENUM
#undef STYLE_FLAG
#undef STYLE_INT
}

bool Resolve(const weasel::StyleConfigReader& config,
             weasel::UIStyle& style,
             bool initialize,
             std::string_view theme,
             bool colors_only) {
  if (!config.context || !config.string || !config.integer || !config.boolean)
    return false;

  // The server asks for colors even when a schema has no theme. On that
  // common no-op path, avoid building a style snapshot or calling Rust.
  char configured_theme[256]{};
  if (colors_only && theme.empty()) {
    if (!config.string(config.context, "style/color_scheme", configured_theme,
                       sizeof(configured_theme) - 1))
      return false;
    theme = configured_theme;
  }

  ConfigContext context{config, std::nullopt};
  const RawConfig reader{&context, ReadText, ReadInt, ReadBool};
  RawValues values{
#define STYLE_INT(name) static_cast<std::int32_t>(style.name),
#define STYLE_FLAG(name) STYLE_INT(name)
#define STYLE_ENUM(name) STYLE_INT(name)
#define STYLE_COLOR(name) STYLE_INT(name)
#include "../rust/weasel-core/fields.inc"
#undef STYLE_COLOR
#undef STYLE_ENUM
#undef STYLE_FLAG
#undef STYLE_INT
  };
  const auto* name = reinterpret_cast<const std::uint8_t*>(theme.data());
  if (colors_only) {
    // A colors-only lookup updates the numeric snapshot, not its strings.
    if (!weasel_style_resolve(&reader, &values, nullptr, name, theme.size(),
                              false, true, nullptr, nullptr))
      return false;
    ApplyValues(style, values);
    return true;
  }

  WideView views[std::size(kTextFields)]{};
  for (std::size_t i = 0; i < std::size(kTextFields); ++i) {
    const auto& text = style.*kTextFields[i];
    views[i] = {reinterpret_cast<const std::uint16_t*>(text.data()),
                text.size()};
  }
  // A callback failure must not leave a partially-applied style in the UI.
  auto updated = style;
  if (!weasel_style_resolve(&reader, &values, &views, name, theme.size(),
                            initialize, false, &updated, WriteText))
    return false;
  ApplyValues(updated, values);
  style = std::move(updated);
  return true;
}
// The old native preview/test entry point still receives a RimeConfig. The
// actual Server uses the typed Rust-owned configuration reader instead.
struct NativeReader {
  RimeApi* api;
  RimeConfig* config;
};

weasel::StyleConfigReader ReadNative(const NativeReader& context) {
  return {&context,
          [](const void* ptr, const char* key, char* buffer, size_t size) {
            const auto& ctx = *static_cast<const NativeReader*>(ptr);
            return !!ctx.api->config_get_string(ctx.config, key, buffer, size);
          },
          [](const void* ptr, const char* key, int* output) {
            const auto& ctx = *static_cast<const NativeReader*>(ptr);
            return !!ctx.api->config_get_int(ctx.config, key, output);
          },
          [](const void* ptr, const char* key, int* output) {
            const auto& ctx = *static_cast<const NativeReader*>(ptr);
            return !!ctx.api->config_get_bool(ctx.config, key, output);
          }};
}
}  // namespace

bool weasel::ResolveUIStyle(const StyleConfigReader& config,
                            UIStyle& style,
                            bool initialize,
                            std::string_view theme,
                            bool colors_only) {
  return Resolve(config, style, initialize, theme, colors_only);
}

void LoadWeaselUIStyle(RimeConfig* config,
                       weasel::UIStyle& style,
                       bool initialize,
                       const std::string& theme) {
  const NativeReader reader{rime_get_api(), config};
  if (reader.api && config)
    weasel::ResolveUIStyle(ReadNative(reader), style, initialize, theme, false);
}

bool LoadWeaselUIStyleColors(RimeConfig* config,
                             weasel::UIStyle& style,
                             const std::string& theme) {
  const NativeReader reader{rime_get_api(), config};
  return reader.api && config &&
         weasel::ResolveUIStyle(ReadNative(reader), style, false, theme, true);
}
