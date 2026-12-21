#ifdef WEASEL_RUST_STYLE
#include <windows.h>
#include <rime_api.h>
#include <WeaselIPCData.h>
#include <WeaselStyleRust.h>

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
  RimeApi* api;
  RimeConfig* config;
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
static_assert(weasel::UIStyle::COMPOSITION == 0 && weasel::UIStyle::PREVIEW == 1 &&
              weasel::UIStyle::PREVIEW_ALL == 2);
static_assert(weasel::UIStyle::NONE == 0 && weasel::UIStyle::SEMI_HILITE == 1 &&
              weasel::UIStyle::HILITE == 2);
static_assert(weasel::UIStyle::DEFAULT == 0 && weasel::UIStyle::CLEARTYPE == 1 &&
              weasel::UIStyle::GRAYSCALE == 2 && weasel::UIStyle::ALIASED == 3 &&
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
    std::uint8_t (*write_text)(void*, std::size_t, const std::uint16_t*, std::size_t));

std::intptr_t ReadText(void* context,
                       const char* key,
                       std::uint8_t* buffer,
                       std::size_t capacity) noexcept {
  auto& cfg = *static_cast<ConfigContext*>(context);
  auto* text = reinterpret_cast<char*>(buffer);
  if (!cfg.api->config_get_string(cfg.config, key, text, capacity))
    return -1;
  const auto* end = static_cast<const char*>(std::memchr(text, 0, capacity));
  return end ? end - text : static_cast<std::intptr_t>(capacity);
}

std::uint8_t ReadInt(void* context,
                     const char* key,
                     std::int32_t* output) noexcept {
  auto& cfg = *static_cast<ConfigContext*>(context);
  int value = 0;
  if (!cfg.api->config_get_int(cfg.config, key, &value))
    return 0;
  *output = value;
  return 1;
}

std::uint8_t ReadBool(void* context,
                      const char* key,
                      std::int32_t* output) noexcept {
  auto& cfg = *static_cast<ConfigContext*>(context);
  Bool value = False;
  if (!cfg.api->config_get_bool(cfg.config, key, &value))
    return 0;
  *output = value != False;
  return 1;
}

constexpr std::wstring weasel::UIStyle::*kTextFields[] = {
    &weasel::UIStyle::font_face,
    &weasel::UIStyle::label_font_face,
    &weasel::UIStyle::comment_font_face,
    &weasel::UIStyle::label_text_format,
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
#define STYLE_ENUM(name) style.name = static_cast<decltype(style.name)>( \
      static_cast<std::underlying_type_t<decltype(style.name)>>(values.name));
#define STYLE_COLOR(name) STYLE_INT(name)
#include "../rust/weasel-core/fields.inc"
#undef STYLE_COLOR
#undef STYLE_ENUM
#undef STYLE_FLAG
#undef STYLE_INT
}

bool Resolve(RimeConfig* config,
             weasel::UIStyle& style,
             bool initialize,
             std::string_view theme,
             bool colors_only) {
  auto* api = rime_get_api();
  if (!api || !config)
    return false;

  // The server asks for colors even when a schema has no theme. On that
  // common no-op path, avoid building a style snapshot or calling Rust.
  char configured_theme[256]{};
  if (colors_only && theme.empty()) {
    if (!api->config_get_string(config, "style/color_scheme", configured_theme,
                                sizeof(configured_theme) - 1))
      return false;
    theme = configured_theme;
  }

  ConfigContext context{api, config};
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
    views[i] = {reinterpret_cast<const std::uint16_t*>(text.data()), text.size()};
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
}  // namespace

void LoadWeaselUIStyle(RimeConfig* config,
                       weasel::UIStyle& style,
                       bool initialize,
                       const std::string& theme) {
  Resolve(config, style, initialize, theme, false);
}

bool LoadWeaselUIStyleColors(RimeConfig* config,
                             weasel::UIStyle& style,
                             const std::string& theme) {
  return Resolve(config, style, false, theme, true);
}
#endif
