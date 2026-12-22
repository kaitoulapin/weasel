#include <algorithm>
#include <RimeWithWeasel.h>
#include <WeaselThemePreview.h>
#include <WeaselStyleColor.h>
#include <WeaselStyleKeys.h>
#include <charconv>
#include <commctrl.h>
#include <rime_api.h>
#include <algorithm>
#include <memory>
#include <string>

namespace {

struct GlobalStyleField {
  const char* key;
  const char* kind;
};
constexpr GlobalStyleField kGlobalStyleFields[] = {
#define STYLE_FIELD(key, kind) {key, #kind},
#include <WeaselGlobalStyleFields.inc>
#undef STYLE_FIELD
};

bool ApplyGlobalStyleValue(RimeApi* api,
                           RimeConfig* config,
                           const char* key,
                           const char* value) {
  const auto field = std::find_if(
      std::begin(kGlobalStyleFields), std::end(kGlobalStyleFields),
      [&](const auto& entry) { return std::string_view(entry.key) == key; });
  if (field == std::end(kGlobalStyleFields))
    return false;
  const std::string_view kind(field->kind), text(value), path(key);
  if (text.size() > 2000)
    return false;
  if (kind == "Boolean") {
    return (text == "true" || text == "false") &&
           api->config_set_bool(config, key, text == "true");
  }
  if (kind == "Integer") {
    int number = 0;
    const auto parsed =
        std::from_chars(text.data() + (!text.empty() && text.front() == '+'),
                        text.data() + text.size(), number);
    if (parsed.ec != std::errc{} || parsed.ptr != text.data() + text.size() ||
        number < -4096 || number > 4096 ||
        ((path == "style/font_point" || path == "style/label_font_point" ||
          path == "style/comment_font_point") &&
         (number < 0 || number > 256)))
      return false;
    return api->config_set_int(config, key, number);
  }
  if (kind != "Text") {
    const auto& legacy = weasel::GetStyleKeys();
    const auto entry =
        std::find_if(legacy.begin(), legacy.end(),
                     [&](const auto& item) { return path == item.key; });
    if (entry == legacy.end() || !entry->choices ||
        std::none_of(entry->choices, entry->choices + entry->choice_count,
                     [&](const auto& choice) { return text == choice.value; }))
      return false;
  }
  if (path == "style/label_format") {
    // Match the single-string native formatter's argument contract.
    bool placeholder = false;
    const auto wide_length = MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS,
                                                 value, -1, nullptr, 0);
    if (wide_length <= 0 || wide_length > 65)
      return false;
    for (size_t i = 0; i < text.size(); ++i) {
      if (text[i] != '%')
        continue;
      if (++i == text.size())
        return false;
      if (text[i] == '%')
        continue;
      if (text[i] != 's' || placeholder)
        return false;
      placeholder = true;
    }
  }
  if (path == "style/layout/type" &&
      (!api->config_set_bool(config, "style/fullscreen", False) ||
       !api->config_set_bool(config, "style/vertical_text", False) ||
       !api->config_set_string(config, "style/text_orientation", "")))
    return false;
  return api->config_set_string(config, key, value);
}

// A preview belongs to the GPUI event thread. Its native RimeConfig is an
// isolated YAML document, never an engine session or a deployer handle.
class Preview {
 public:
  explicit Preview(HWND editor) : editor_(editor) {
    context_.preedit = weasel::Text(L"小狼毫pei se\u2038");
    weasel::TextAttribute attribute(3, 9, weasel::HIGHLIGHTED);
    attribute.range.cursor = 9;
    context_.preedit.attributes.push_back(attribute);
    context_.cinfo.currentPage = 0;
    context_.cinfo.totalPages = 2;
    context_.cinfo.is_last_page = false;
    context_.cinfo.highlighted = 0;
    context_.cinfo.labels = {weasel::Text(L"1"), weasel::Text(L"2"),
                             weasel::Text(L"3"), weasel::Text(L"4"),
                             weasel::Text(L"5")};
    context_.cinfo.candies = {weasel::Text(L"配色"), weasel::Text(L"陪"),
                              weasel::Text(L"配"), weasel::Text(L"赔"),
                              weasel::Text(L"培")};
    context_.cinfo.comments = {weasel::Text(L"pei se"), weasel::Text(L"pei"),
                               weasel::Text(L"pei"), weasel::Text(L"pei"),
                               weasel::Text(L"pei")};
    status_.composing = true;
    status_.schema_name = L"朙月拼音";
    status_.schema_id = L"luna_pinyin";
  }

  ~Preview() {
    if (editor_ && IsWindow(editor_))
      RemoveWindowSubclass(editor_, Subclass, reinterpret_cast<UINT_PTR>(this));
    ui_.Destroy(true);
    if (SUCCEEDED(com_))
      CoUninitialize();
  }

  bool Attach(HWND owner) {
    if (FAILED(com_) && com_ != RPC_E_CHANGED_MODE)
      return false;
    if (owner && IsWindow(owner))
      SetWindowLongPtrW(editor_, GWLP_HWNDPARENT,
                        reinterpret_cast<LONG_PTR>(owner));
    return SetWindowSubclass(editor_, Subclass,
                             reinterpret_cast<UINT_PTR>(this),
                             reinterpret_cast<DWORD_PTR>(this)) != FALSE;
  }

  bool Update(const char* yaml,
              const char* preset,
              const char* const* keys,
              const char* const* values,
              size_t count,
              uint32_t* resolved,
              size_t capacity,
              bool global_style = false) {
    if (!editor_ || !yaml || !preset || (!keys && count) ||
        (!values && count) ||
        count > (global_style ? std::size(kGlobalStyleFields)
                              : weasel::GetColorKeys().size()) ||
        !resolved || capacity != weasel::GetColorKeys().size())
      return false;

    struct Config {
      RimeApi* api = rime_get_api();
      RimeConfig raw{};
      ~Config() {
        if (raw.ptr)
          api->config_close(&raw);
      }
    } config;
    if (!config.api || !config.api->config_load_string(&config.raw, yaml))
      return false;

    const std::string prefix =
        std::string("preset_color_schemes/") + preset + "/";
    char format_buffer[32]{};
    config.api->config_get_string(&config.raw,
                                  (prefix + "color_format").c_str(),
                                  format_buffer, sizeof(format_buffer));
    const std::string format_name(format_buffer);
    const auto format = format_name == "rgba"   ? weasel::COLOR_RGBA
                        : format_name == "argb" ? weasel::COLOR_ARGB
                                                : weasel::COLOR_ABGR;
    std::optional<weasel::system_theme::Palette> palette;
    for (size_t i = 0; i < count; ++i) {
      if (!keys[i] || !values[i])
        return false;
      if (global_style) {
        if (!ApplyGlobalStyleValue(config.api, &config.raw, keys[i], values[i]))
          return false;
        continue;
      }
      const auto& allowed = weasel::GetColorKeys();
      if (std::none_of(allowed.begin(), allowed.end(), [&](const char* key) {
            return std::string_view(key) == keys[i];
          }))
        return false;
      unsigned int parsed = 0;
      if (!weasel::ResolveThemeColor(values[i], format, &parsed, palette) ||
          !config.api->config_set_string(&config.raw,
                                         (prefix + keys[i]).c_str(), values[i]))
        return false;
    }

    // Apply the overlay before the real resolver so inherited/derived colors
    // match an actual deployment, not just a paint-time field override.
    weasel::UIStyle style;
    LoadWeaselUIStyle(&config.raw, style, true, preset);
    if (style.font_face.empty())
      style.font_face = L"Microsoft YaHei";
    if (style.label_font_face.empty())
      style.label_font_face = style.font_face;
    if (style.comment_font_face.empty())
      style.comment_font_face = style.font_face;
    style.client_caps |= weasel::INLINE_PREEDIT_CAPABLE;
    // A fullscreen preset should still remain a small preview: fullscreen
    // placement is a property of the live input frontend, not a color edit.
    if (style.layout_type == weasel::UIStyle::LAYOUT_HORIZONTAL_FULLSCREEN)
      style.layout_type = weasel::UIStyle::LAYOUT_HORIZONTAL;
    if (style.layout_type == weasel::UIStyle::LAYOUT_VERTICAL_FULLSCREEN)
      style.layout_type = weasel::UIStyle::LAYOUT_VERTICAL;
    if (style.layout_type == weasel::UIStyle::LAYOUT_VERTICAL_TEXT_FULLSCREEN)
      style.layout_type = weasel::UIStyle::LAYOUT_VERTICAL_TEXT;
    for (size_t i = 0; i < capacity; ++i) {
      auto field = weasel::GetStyleColorField(style, weasel::GetColorKeys()[i]);
      if (!field)
        return false;
      resolved[i] = static_cast<uint32_t>(*field);
    }
    ui_.style() = std::move(style);
    if (!ui_.hwnd() && !ui_.Create(editor_, true))
      return false;
    ui_.Update(context_, status_);
    ui_.Refresh();
    Sync();
    return true;
  }

 private:
  void Sync() {
    if (!editor_ || !ui_.hwnd())
      return;
    if (!IsWindowVisible(editor_) || IsIconic(editor_)) {
      ui_.Hide();
    } else {
      ui_.RepositionPreview();
      if (!ui_.IsShown())
        ui_.Show();
    }
  }

  static LRESULT CALLBACK Subclass(HWND window,
                                   UINT message,
                                   WPARAM wp,
                                   LPARAM lp,
                                   UINT_PTR id,
                                   DWORD_PTR ref) noexcept {
    auto* self = reinterpret_cast<Preview*>(ref);
    if (message == WM_NCDESTROY) {
      self->editor_ = nullptr;
      self->ui_.Destroy(true);
      RemoveWindowSubclass(window, Subclass, id);
      return DefSubclassProc(window, message, wp, lp);
    }
    if (message == WM_WINDOWPOSCHANGED || message == WM_SHOWWINDOW ||
        message == WM_SIZE) {
      try {
        self->Sync();
      } catch (...) {
      }
    }
    return DefSubclassProc(window, message, wp, lp);
  }

  HWND editor_;
  HRESULT com_ = CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED);
  weasel::UI ui_;
  weasel::Context context_;
  weasel::Status status_;
};

}  // namespace

extern "C" void* weasel_preview_create(HWND editor, HWND owner) noexcept {
  try {
    if (!editor || !IsWindow(editor))
      return nullptr;
    auto preview = std::make_unique<Preview>(editor);
    return preview->Attach(owner) ? preview.release() : nullptr;
  } catch (...) {
    return nullptr;
  }
}

extern "C" int weasel_preview_update(void* handle,
                                     const char* yaml,
                                     const char* preset,
                                     const char* const* keys,
                                     const char* const* values,
                                     size_t count,
                                     uint32_t* resolved,
                                     size_t capacity) noexcept {
  try {
    return handle && static_cast<Preview*>(handle)->Update(
                         yaml, preset, keys, values, count, resolved, capacity);
  } catch (...) {
    return 0;
  }
}

extern "C" int weasel_preview_update_style(void* handle,
                                           const char* yaml,
                                           const char* preset,
                                           const char* const* keys,
                                           const char* const* values,
                                           size_t count,
                                           uint32_t* resolved,
                                           size_t capacity) noexcept {
  try {
    return handle &&
           static_cast<Preview*>(handle)->Update(
               yaml, preset, keys, values, count, resolved, capacity, true);
  } catch (...) {
    return 0;
  }
}

extern "C" void weasel_preview_destroy(void* handle) noexcept {
  delete static_cast<Preview*>(handle);
}
