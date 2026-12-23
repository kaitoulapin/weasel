module;
#include <windows.h>
#include <roapi.h>
#include <winstring.h>
#include <windows.ui.viewmanagement.h>
#include <wrl.h>

module weasel.system_theme;
import std;

#pragma comment(lib, "runtimeobject.lib")

namespace weasel::system_theme {
namespace {
using namespace ABI::Windows::UI::ViewManagement;
using Microsoft::WRL::ComPtr;

struct color_entry {
  UIColorType type;
  int fallback;
};
constexpr std::array<color_entry, color_names.size()> colors{{
    {UIColorType_Accent, COLOR_HIGHLIGHT},
    {UIColorType_AccentLight1, COLOR_HIGHLIGHT},
    {UIColorType_AccentLight2, COLOR_HIGHLIGHT},
    {UIColorType_AccentLight3, COLOR_HIGHLIGHT},
    {UIColorType_AccentDark1, COLOR_HIGHLIGHT},
    {UIColorType_AccentDark2, COLOR_HIGHLIGHT},
    {UIColorType_AccentDark3, COLOR_HIGHLIGHT},
    {UIColorType_Foreground, COLOR_WINDOWTEXT},
    {UIColorType_Background, COLOR_WINDOW},
}};

ComPtr<IUISettings3> open_settings() {
  static constexpr wchar_t name_text[] =
      L"Windows.UI.ViewManagement.UISettings";
  HSTRING_HEADER header{};
  HSTRING name{};
  ComPtr<IInspectable> instance;
  ComPtr<IUISettings3> settings;
  if (SUCCEEDED(::WindowsCreateStringReference(
          name_text, ARRAYSIZE(name_text) - 1, &header, &name)) &&
      SUCCEEDED(::RoActivateInstance(name, &instance))) {
    instance.As(&settings);
  }
  return settings;
}

palette read_palette(IUISettings3* settings) {
  palette result{};
  for (size_t i = 0; i < colors.size(); ++i) {
    ABI::Windows::UI::Color color{};
    if (settings &&
        SUCCEEDED(settings->GetColorValue(colors[i].type, &color))) {
      result[i] = (static_cast<unsigned int>(color.A) << 24) |
                  (static_cast<unsigned int>(color.B) << 16) |
                  (static_cast<unsigned int>(color.G) << 8) | color.R;
    } else {
      result[i] = 0xff000000 | ::GetSysColor(colors[i].fallback);
    }
  }
  return result;
}

// Each process owns its cache; previews query Windows when no server owns it.
std::mutex cache_mutex;
std::optional<palette> cached_palette;
}  // namespace

bool is_reference(std::string_view value) noexcept {
  return std::ranges::find(color_names, value) != color_names.end();
}
bool resolve(const palette& values,
             std::string_view value,
             unsigned int* result) noexcept {
  if (!result)
    return false;
  for (size_t i = 0; i < color_names.size(); ++i) {
    if (color_names[i] == value) {
      *result = values[i];
      return true;
    }
  }
  return false;
}

palette snapshot() {
  {
    const std::lock_guard guard(cache_mutex);
    if (cached_palette)
      return *cached_palette;
  }
  const runtime_apartment apartment;
  return read_palette(open_settings().Get());
}

std::optional<palette> query_system_palette() {
  const runtime_apartment apartment;
  const auto settings = open_settings();
  if (!settings)
    return std::nullopt;
  return read_palette(settings.Get());
}

runtime_apartment::runtime_apartment()
    : result_(::RoInitialize(RO_INIT_SINGLETHREADED)) {}
runtime_apartment::~runtime_apartment() {
  if (SUCCEEDED(result_))
    ::RoUninitialize();
}

observer::observer(HWND window, UINT message)
    : settings_(open_settings()), target_(std::make_shared<target>(window)) {
  if (settings_) {
    using event = ABI::Windows::Foundation::ITypedEventHandler<UISettings*,
                                                               IInspectable*>;
    const auto callback = Microsoft::WRL::Callback<event>(
        [target = target_, message](IUISettings*, IInspectable*) -> HRESULT {
          // WinRT may call from a worker: never access Rime or render here.
          const std::lock_guard guard(target->mutex);
          if (target->window)
            ::PostMessageW(target->window, message, 0, 0);
          return S_OK;
        });
    if (callback)
      subscribed_ =
          SUCCEEDED(settings_->add_ColorValuesChanged(callback.Get(), &token_));
  }
  refresh();
}

observer::~observer() {
  {
    const std::lock_guard guard(target_->mutex);
    target_->window = nullptr;
  }
  if (subscribed_)
    settings_->remove_ColorValuesChanged(token_);
  const std::lock_guard guard(cache_mutex);
  cached_palette.reset();
}

bool observer::refresh() const {
  const auto values = read_palette(settings_.Get());
  const std::lock_guard guard(cache_mutex);
  if (cached_palette == values)
    return false;
  cached_palette = values;
  return true;
}

scoped_palette_override::scoped_palette_override(palette colors) {
  const std::lock_guard guard(cache_mutex);
  previous_ = std::exchange(cached_palette, colors);
}
scoped_palette_override::~scoped_palette_override() {
  const std::lock_guard guard(cache_mutex);
  cached_palette = previous_;
}
void scoped_palette_override::update(palette colors) {
  const std::lock_guard guard(cache_mutex);
  cached_palette = colors;
}
}  // namespace weasel::system_theme
