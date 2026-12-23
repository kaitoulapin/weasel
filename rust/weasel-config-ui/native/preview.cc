#include <preview.h>
#include <WeaselUI.h>
#include <WeaselStyleKeys.h>
#include <commctrl.h>
#include <rime_api.h>
#include <wil/resource.h>

import std;
import weasel.engine;
import weasel.style.color;
import weasel.system_theme;

namespace {

enum class style_kind {
  boolean,
  integer,
  text,
  layout_type,
  align_type,
  preedit_type,
  antialias,
  hover_type
};
struct global_style_field {
  std::string_view key;
  style_kind kind;
};
constexpr std::array global_style_fields{
// One declaration list supplies both the Rust and C++ style schemas.
// NOLINTNEXTLINE(cppcoreguidelines-macro-usage)
#define STYLE_FIELD(key, kind) global_style_field{key, style_kind::kind},
#include <WeaselGlobalStyleFields.inc>
#undef STYLE_FIELD
};
enum class preview_scope { preset, global_style };
constexpr std::size_t max_style_text_length = 2000;
constexpr int max_layout_extent = 4096;
constexpr int max_font_point = 256;
constexpr int max_label_format_length_with_nul = 65;
constexpr std::size_t color_format_buffer_size = 32;
constexpr int preview_highlight_end = 9;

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
  if (text.size() > max_style_text_length)
    return false;
  if (kind == style_kind::boolean) {
    return (text == "true" || text == "false") &&
           api->config_set_bool(config, key, text == "true");
  }
  if (kind == style_kind::integer) {
    int number = 0;
    auto number_text = text;
    if (!number_text.empty() && number_text.front() == '+')
      number_text.remove_prefix(1);
    const auto last = std::to_address(number_text.end());
    const auto parsed = std::from_chars(number_text.data(), last, number);
    if (parsed.ec != std::errc{} || parsed.ptr != last ||
        number < -max_layout_extent || number > max_layout_extent ||
        ((path == "style/font_point" || path == "style/label_font_point" ||
          path == "style/comment_font_point") &&
         (number < 0 || number > max_font_point)))
      return false;
    return api->config_set_int(config, key, number);
  }
  if (kind != style_kind::text) {
    const auto& legacy = weasel::get_style_keys();
    const auto entry = std::ranges::find_if(
        legacy, [&](const auto& item) { return path == item.key; });
    if (entry == legacy.end() ||
        std::ranges::find(entry->choices, text) == entry->choices.end())
      return false;
  }
  if (path == "style/label_format") {
    // Match the single-string native formatter's argument contract.
    bool placeholder = false;
    const auto wide_length = MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS,
                                                 value, -1, nullptr, 0);
    if (wide_length <= 0 || wide_length > max_label_format_length_with_nul)
      return false;
    bool pending_percent = false;
    for (const char character : text) {
      if (!pending_percent) {
        pending_percent = character == '%';
        continue;
      }
      pending_percent = false;
      if (character == '%')
        continue;
      if (character != 's' || placeholder)
        return false;
      placeholder = true;
    }
    if (pending_percent)
      return false;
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
    weasel::TextAttribute attribute(3, preview_highlight_end,
                                    weasel::HIGHLIGHTED);
    attribute.range.cursor = preview_highlight_end;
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
      RemoveWindowSubclass(editor_, subclass, subclass_id());
    ui_.Destroy(true);
  }

  bool attach(HWND owner) {
    if (FAILED(com_) && com_ != RPC_E_CHANGED_MODE)
      return false;
    // GWLP_HWNDPARENT accepts an HWND encoded as LONG_PTR.
    // NOLINTBEGIN(cppcoreguidelines-pro-type-reinterpret-cast)
    if (owner && IsWindow(owner))
      SetWindowLongPtrW(editor_, GWLP_HWNDPARENT,
                        reinterpret_cast<LONG_PTR>(owner));
    // NOLINTEND(cppcoreguidelines-pro-type-reinterpret-cast)
    subclassed_ = SetWindowSubclass(editor_, subclass, subclass_id(),
                                    subclass_id()) != FALSE;
    return subclassed_;
  }

  bool update(const char* yaml,
              const char* preset,
              std::span<const char* const> keys,
              std::span<const char* const> values,
              std::span<std::uint32_t> resolved,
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
    std::array<char, color_format_buffer_size> format_buffer{};
    api->config_get_string(&config, (prefix + "color_format").c_str(),
                           format_buffer.data(), format_buffer.size());
    const std::string_view format_name(format_buffer.begin(),
                                       std::ranges::find(format_buffer, '\0'));
    const auto format = format_name == "rgba"   ? weasel::color_format::rgba
                        : format_name == "argb" ? weasel::color_format::argb
                                                : weasel::color_format::abgr;
    std::optional<weasel::system_theme::palette> palette;
    for (const auto [key, value] : std::views::zip(keys, values)) {
      if (!key || !value)
        return false;
      if (scope == preview_scope::global_style) {
        if (!apply_global_style_value(api, &config, key, value))
          return false;
        continue;
      }
      const auto& allowed = weasel::get_color_keys();
      if (std::ranges::none_of(allowed, [key](const char* allowed_key) {
            return std::string_view(allowed_key) == key;
          }))
        return false;
      unsigned int parsed = 0;
      if (!weasel::resolve_theme_color(value, format, &parsed, palette) ||
          !api->config_set_string(&config, (prefix + key).c_str(), value))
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
    for (auto&& [output, key] :
         std::views::zip(resolved, weasel::get_color_keys())) {
      const auto* field =
          weasel::get_style_color_field(std::as_const(style), key);
      if (!field)
        return false;
      output = static_cast<std::uint32_t>(*field);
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
  UINT_PTR subclass_id() const noexcept {
    // Win32 subclass IDs and reference data carry pointer-sized integers.
    // NOLINTNEXTLINE(cppcoreguidelines-pro-type-reinterpret-cast)
    return reinterpret_cast<UINT_PTR>(this);
  }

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
    // The reference data is the same pointer passed to SetWindowSubclass.
    // NOLINTNEXTLINE(cppcoreguidelines-pro-type-reinterpret-cast)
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
                   std::uint32_t* resolved,
                   size_t capacity,
                   preview_scope scope) noexcept {
  if (!handle || !yaml || !preset || (!keys && count) || (!values && count) ||
      count > (scope == preview_scope::global_style
                   ? global_style_fields.size()
                   : weasel::get_color_keys().size()) ||
      !resolved || capacity != weasel::get_color_keys().size())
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
                                     std::uint32_t* resolved,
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
                                           std::uint32_t* resolved,
                                           size_t capacity) noexcept {
  return update_preview(handle, yaml, preset, keys, values, count, resolved,
                        capacity, preview_scope::global_style);
}

extern "C" void weasel_preview_destroy(void* handle) noexcept {
  const std::unique_ptr<theme_preview> preview{
      static_cast<theme_preview*>(handle)};
}
