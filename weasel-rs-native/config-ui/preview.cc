#include <preview.h>
#include <weasel_preview_bridge.h>
#include <WeaselUI.h>
#include <WeaselStyleKeys.h>
#include <commctrl.h>
#include <rime_api.h>
#include <wil/resource.h>

import std;
import weasel.engine.native;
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

}  // namespace

namespace weasel::native_preview {

// A preview belongs to the GPUI event thread. Its native RimeConfig is an
// isolated YAML document, never an engine session or a deployer handle.
class preview_owner::implementation {
 public:
  explicit implementation(HWND editor) : editor_(editor) {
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

  implementation(const implementation&) = delete;
  implementation& operator=(const implementation&) = delete;
  implementation(implementation&&) = delete;
  implementation& operator=(implementation&&) = delete;

  ~implementation() {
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
              rust::Slice<const change> changes,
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

    // The isolated compiled Rabbit snapshot also carries the global renderer
    // choice. A stock Weasel fallback must keep the default renderer, even
    // when a legacy customization contains old experimental keys.
    std::array<char, color_format_buffer_size> rabbit_version{};
    std::array<char, color_format_buffer_size> config_version{};
    const bool rabbit_available =
        api->config_get_string(&config, "rabbit_config_version",
                               rabbit_version.data(), rabbit_version.size()) &&
        rabbit_version[0] == '1' && rabbit_version[1] == '\0' &&
        api->config_get_string(&config, "config_version", config_version.data(),
                               config_version.size()) &&
        config_version.front() != '\0';
    std::array<char, color_format_buffer_size> backend{};
    api->config_get_string(&config, "experimental/render_backend",
                           backend.data(), backend.size());
    std::array<char, color_format_buffer_size> gpu_backend{};
    api->config_get_string(&config, "experimental/vello_gpu_backend",
                           gpu_backend.data(), gpu_backend.size());
    ui_.set_vello_requested(
        rabbit_available &&
            std::string_view(backend.begin(),
                             std::ranges::find(backend, '\0')) == "vello",
        std::string_view(gpu_backend.begin(),
                         std::ranges::find(gpu_backend, '\0')));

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
    for (const auto& change : changes) {
      const auto key_storage = std::string(change.key);
      const auto value_storage = std::string(change.value);
      if (key_storage.contains('\0') || value_storage.contains('\0'))
        return false;
      const auto* key = key_storage.c_str();
      const auto* value = value_storage.c_str();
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
    load_ui_style(&config, style, true, preset);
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
    auto* self = reinterpret_cast<implementation*>(ref);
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

preview_owner::preview_owner(HWND editor)
    : impl_(std::make_unique<implementation>(editor)) {}
preview_owner::~preview_owner() = default;

static bool on_ui_thread(std::intptr_t window) noexcept {
  // HWND is an opaque pointer-sized Windows handle.
  // NOLINTNEXTLINE(cppcoreguidelines-pro-type-reinterpret-cast)
  const auto hwnd = reinterpret_cast<HWND>(window);
  return hwnd &&
         GetWindowThreadProcessId(hwnd, nullptr) == GetCurrentThreadId();
}

std::unique_ptr<preview_owner> create_preview(std::intptr_t editor,
                                              std::intptr_t owner) noexcept {
  try {
    if (!on_ui_thread(editor))
      return {};
    // NOLINTBEGIN(cppcoreguidelines-pro-type-reinterpret-cast)
    auto preview =
        std::make_unique<preview_owner>(reinterpret_cast<HWND>(editor));
    if (!preview->impl_->attach(reinterpret_cast<HWND>(owner)))
      return {};
    // NOLINTEND(cppcoreguidelines-pro-type-reinterpret-cast)
    return preview;
  } catch (...) {
    return {};
  }
}

bool preview_owner::update(rust::Str yaml,
                           rust::Str preset,
                           rust::Slice<const change> changes,
                           bool global_style,
                           rust::Slice<std::uint32_t> colors) noexcept {
  const auto scope =
      global_style ? preview_scope::global_style : preview_scope::preset;
  if (changes.size() > (global_style ? global_style_fields.size()
                                     : weasel::get_color_keys().size()) ||
      colors.size() != weasel::get_color_keys().size())
    return false;
  try {
    const std::string yaml_text(yaml), preset_text(preset);
    if (yaml_text.contains('\0') || preset_text.contains('\0'))
      return false;
    return impl_->update(yaml_text.c_str(), preset_text.c_str(), changes,
                         {colors.data(), colors.size()}, scope);
  } catch (...) {
    return false;
  }
}
}  // namespace weasel::native_preview
