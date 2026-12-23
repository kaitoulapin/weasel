#include <RimeWithWeasel.h>
#include <preview.h>
#include <WeaselStyleColor.h>
#include <WeaselStyleKeys.h>
#include <charconv>
#include <commctrl.h>
#include <rime_api.h>
#include <algorithm>
#include <memory>
#include <string>
#include <string_view>
#include <span>
#include <array>
#include <optional>
#include <utility>
#include <wil/resource.h>

namespace {

enum class style_kind {
  Boolean,
  Integer,
  Text,
  LayoutType,
  AlignType,
  PreeditType,
  Antialias,
  HoverType
};
struct global_style_field {
  std::string_view key;
  style_kind kind;
};
constexpr std::array global_style_fields{
#define STYLE_FIELD(key, kind) global_style_field{key, style_kind::kind},
#include <WeaselGlobalStyleFields.inc>
#undef STYLE_FIELD
};
enum class preview_scope { preset, global_style };

bool apply_global_style_value(RimeApi* api,
                              RimeConfig* config,
                              const char* key,
                              const char* value) {
  const std::string_view text(value), path(key);
  const auto field =
      std::ranges::find(global_style_fields, path, &global_style_field::key);
  if (field == global_style_fields.end())
    return false;
  const auto kind = field->kind;
  if (text.size() > 2000)
    return false;
  if (kind == style_kind::Boolean) {
    return (text == "true" || text == "false") &&
           api->config_set_bool(config, key, text == "true");
  }
  if (kind == style_kind::Integer) {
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
  if (kind != style_kind::Text) {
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
class theme_preview {
 public:
  explicit theme_preview(HWND editor) : editor_(editor) {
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

  theme_preview(const theme_preview&) = delete;
  theme_preview& operator=(const theme_preview&) = delete;
  theme_preview(theme_preview&&) = delete;
  theme_preview& operator=(theme_preview&&) = delete;

  ~theme_preview() {
    if (subclassed_ && editor_ && IsWindow(editor_))
      RemoveWindowSubclass(editor_, subclass, reinterpret_cast<UINT_PTR>(this));
    ui_.Destroy(true);
  }

  bool attach(HWND owner) {
    if (FAILED(com_) && com_ != RPC_E_CHANGED_MODE)
      return false;
    if (owner && IsWindow(owner))
      SetWindowLongPtrW(editor_, GWLP_HWNDPARENT,
                        reinterpret_cast<LONG_PTR>(owner));
    subclassed_ =
        SetWindowSubclass(editor_, subclass, reinterpret_cast<UINT_PTR>(this),
                          reinterpret_cast<DWORD_PTR>(this)) != FALSE;
    return subclassed_;
  }

  bool update(const char* yaml,
              const char* preset,
              std::span<const char* const> keys,
              std::span<const char* const> values,
              std::span<uint32_t> resolved,
              preview_scope scope) {
    if (!editor_)
      return false;
    auto* const api = rime_get_api();
    if (!api)
      return false;
    RimeConfig config{};
    const auto close_config = wil::scope_exit([&] {
      if (config.ptr)
        api->config_close(&config);
    });
    if (!api->config_load_string(&config, yaml))
      return false;

    const std::string prefix =
        std::string("preset_color_schemes/") + preset + "/";
    std::array<char, 32> format_buffer{};
    api->config_get_string(&config, (prefix + "color_format").c_str(),
                           format_buffer.data(), format_buffer.size());
    const std::string_view format_name(format_buffer.begin(),
                                       std::ranges::find(format_buffer, '\0'));
    const auto format = format_name == "rgba"   ? weasel::COLOR_RGBA
                        : format_name == "argb" ? weasel::COLOR_ARGB
                                                : weasel::COLOR_ABGR;
    std::optional<weasel::system_theme::Palette> palette;
    for (size_t i = 0; i < keys.size(); ++i) {
      if (!keys[i] || !values[i])
        return false;
      if (scope == preview_scope::global_style) {
        if (!apply_global_style_value(api, &config, keys[i], values[i]))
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
          !api->config_set_string(&config, (prefix + keys[i]).c_str(),
                                  values[i]))
        return false;
    }

    // Apply the overlay before the real resolver so inherited/derived colors
    // match an actual deployment, not just a paint-time field override.
    weasel::UIStyle style{};
    LoadWeaselUIStyle(&config, style, true, preset);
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
    for (size_t i = 0; i < resolved.size(); ++i) {
      const auto* field = weasel::GetStyleColorField(std::as_const(style),
                                                     weasel::GetColorKeys()[i]);
      if (!field)
        return false;
      resolved[i] = static_cast<uint32_t>(*field);
    }
    ui_.style() = std::move(style);
    if (!ui_.hwnd() && !ui_.Create(editor_, true))
      return false;
    ui_.Update(context_, status_);
    ui_.Refresh();
    sync();
    return true;
  }

 private:
  void sync() {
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

  static LRESULT CALLBACK subclass(HWND window,
                                   UINT message,
                                   WPARAM wp,
                                   LPARAM lp,
                                   UINT_PTR id,
                                   DWORD_PTR ref) noexcept {
    auto* self = reinterpret_cast<theme_preview*>(ref);
    if (message == WM_NCDESTROY) {
      self->editor_ = nullptr;
      self->subclassed_ = false;
      RemoveWindowSubclass(window, subclass, id);
      self->ui_.Destroy(true);
      return DefSubclassProc(window, message, wp, lp);
    }
    if (message == WM_WINDOWPOSCHANGED || message == WM_SHOWWINDOW ||
        message == WM_SIZE) {
      try {
        self->sync();
      } catch (...) {
      }
    }
    return DefSubclassProc(window, message, wp, lp);
  }

  HWND editor_;
  const HRESULT com_ = CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED);
  const wil::unique_couninitialize_call apartment_{SUCCEEDED(com_)};
  bool subclassed_ = false;
  weasel::UI ui_;
  weasel::Context context_;
  weasel::Status status_;
};

// Validate the C ABI's raw pointers and lengths before forming C++ views.
int update_preview(void* handle,
                   const char* yaml,
                   const char* preset,
                   const char* const* keys,
                   const char* const* values,
                   size_t count,
                   uint32_t* resolved,
                   size_t capacity,
                   preview_scope scope) noexcept {
  if (!handle || !yaml || !preset || (!keys && count) || (!values && count) ||
      count > (scope == preview_scope::global_style
                   ? global_style_fields.size()
                   : weasel::GetColorKeys().size()) ||
      !resolved || capacity != weasel::GetColorKeys().size())
    return 0;
  try {
    return static_cast<theme_preview*>(handle)->update(
        yaml, preset, {keys, count}, {values, count}, {resolved, capacity},
        scope);
  } catch (...) {
    return 0;
  }
}

}  // namespace

extern "C" void* weasel_preview_create(HWND editor, HWND owner) noexcept {
  try {
    if (!editor || !IsWindow(editor))
      return nullptr;
    auto preview = std::make_unique<theme_preview>(editor);
    return preview->attach(owner) ? preview.release() : nullptr;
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
  return update_preview(handle, yaml, preset, keys, values, count, resolved,
                        capacity, preview_scope::preset);
}

extern "C" int weasel_preview_update_style(void* handle,
                                           const char* yaml,
                                           const char* preset,
                                           const char* const* keys,
                                           const char* const* values,
                                           size_t count,
                                           uint32_t* resolved,
                                           size_t capacity) noexcept {
  return update_preview(handle, yaml, preset, keys, values, count, resolved,
                        capacity, preview_scope::global_style);
}

extern "C" void weasel_preview_destroy(void* handle) noexcept {
  const std::unique_ptr<theme_preview> preview{
      static_cast<theme_preview*>(handle)};
}
