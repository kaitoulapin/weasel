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
  constexpr std::wstring_view name_text =
      L"Windows.UI.ViewManagement.UISettings";
  HSTRING_HEADER header{};
  HSTRING name{};
  ComPtr<IInspectable> instance;
  ComPtr<IUISettings3> settings;
  if (SUCCEEDED(::WindowsCreateStringReference(
          name_text.data(), static_cast<UINT32>(name_text.size()), &header,
          &name)) &&
      SUCCEEDED(::RoActivateInstance(name, &instance))) {
    instance.As(&settings);
  }
  return settings;
}

constexpr int alpha_shift = 24;
constexpr int blue_shift = 16;
constexpr int green_shift = 8;
constexpr unsigned int opaque_alpha = 0xff000000;

palette read_palette(IUISettings3* settings) {
  palette result{};
  std::ranges::transform(
      colors, result.begin(), [settings](const color_entry& entry) {
        ABI::Windows::UI::Color color{};
        if (settings &&
            SUCCEEDED(settings->GetColorValue(entry.type, &color))) {
          return (static_cast<unsigned int>(color.A) << alpha_shift) |
                 (static_cast<unsigned int>(color.B) << blue_shift) |
                 (static_cast<unsigned int>(color.G) << green_shift) | color.R;
        }
        return static_cast<unsigned int>(opaque_alpha |
                                         ::GetSysColor(entry.fallback));
      });
  return result;
}

// Each process owns its cache; previews query Windows when no server owns it.
// Keep the data and its synchronization primitive together.
struct palette_cache {
  std::mutex mutex;
  std::optional<palette> colors;
};

palette_cache& cache() {
  static palette_cache state;
  return state;
}
}  // namespace

bool is_reference(std::string_view value) noexcept {
  return std::ranges::find(color_names, value) != color_names.end();
}
bool resolve(const palette& values,
             std::string_view value,
             unsigned int* result) noexcept {
  if (!result)
    return false;
  const auto found = std::ranges::find(color_names, value);
  if (found == color_names.end())
    return false;
  const auto index = static_cast<std::size_t>(
      std::ranges::distance(color_names.begin(), found));
  *result = values.at(index);
  return true;
}

palette snapshot() {
  {
    auto& state = cache();
    const std::lock_guard guard(state.mutex);
    if (state.colors)
      return *state.colors;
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
  auto& state = cache();
  const std::lock_guard guard(state.mutex);
  state.colors.reset();
}

bool observer::refresh() const {
  const auto values = read_palette(settings_.Get());
  auto& state = cache();
  const std::lock_guard guard(state.mutex);
  if (state.colors == values)
    return false;
  state.colors = values;
  return true;
}

scoped_palette_override::scoped_palette_override(palette colors) {
  auto& state = cache();
  const std::lock_guard guard(state.mutex);
  previous_ = std::exchange(state.colors, colors);
}
scoped_palette_override::~scoped_palette_override() {
  auto& state = cache();
  const std::lock_guard guard(state.mutex);
  state.colors = previous_;
}
void scoped_palette_override::update(palette colors) {
  auto& state = cache();
  const std::lock_guard guard(state.mutex);
  state.colors = colors;
}
}  // namespace weasel::system_theme
