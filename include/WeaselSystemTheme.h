#pragma once

#include <windows.h>
#include <roapi.h>
#include <winstring.h>
#include <windows.ui.viewmanagement.h>
#include <wrl.h>

#include <array>
#include <memory>
#include <mutex>
#include <optional>
#include <string_view>

#pragma comment(lib, "runtimeobject.lib")

namespace weasel {

namespace system_theme {
using namespace ABI::Windows::UI::ViewManagement;
using Microsoft::WRL::ComPtr;

struct ColorEntry {
  std::string_view name;
  UIColorType type;
  int fallback;
};

inline constexpr std::array<ColorEntry, 9> kColors{{
    {"system.accent", UIColorType_Accent, COLOR_HIGHLIGHT},
    {"system.accent_light1", UIColorType_AccentLight1, COLOR_HIGHLIGHT},
    {"system.accent_light2", UIColorType_AccentLight2, COLOR_HIGHLIGHT},
    {"system.accent_light3", UIColorType_AccentLight3, COLOR_HIGHLIGHT},
    {"system.accent_dark1", UIColorType_AccentDark1, COLOR_HIGHLIGHT},
    {"system.accent_dark2", UIColorType_AccentDark2, COLOR_HIGHLIGHT},
    {"system.accent_dark3", UIColorType_AccentDark3, COLOR_HIGHLIGHT},
    {"system.foreground", UIColorType_Foreground, COLOR_WINDOWTEXT},
    {"system.background", UIColorType_Background, COLOR_WINDOW},
}};

using Palette = std::array<unsigned int, kColors.size()>;

inline bool IsReference(std::string_view value) {
  for (const auto& color : kColors) {
    if (color.name == value)
      return true;
  }
  return false;
}

inline bool Resolve(const Palette& palette,
                    std::string_view value,
                    unsigned int* result) {
  for (size_t i = 0; i < kColors.size(); ++i) {
    if (kColors[i].name == value) {
      *result = palette[i];
      return true;
    }
  }
  return false;
}

class RuntimeApartment {
 public:
  RuntimeApartment() : result_(::RoInitialize(RO_INIT_SINGLETHREADED)) {}
  ~RuntimeApartment() {
    if (SUCCEEDED(result_))
      ::RoUninitialize();
  }
  RuntimeApartment(const RuntimeApartment&) = delete;
  RuntimeApartment& operator=(const RuntimeApartment&) = delete;

 private:
  HRESULT result_;
};

inline ComPtr<IUISettings3> OpenSettings() {
  static constexpr wchar_t kClass[] = L"Windows.UI.ViewManagement.UISettings";
  HSTRING_HEADER header{};
  HSTRING name{};
  ComPtr<IInspectable> instance;
  ComPtr<IUISettings3> settings;
  if (SUCCEEDED(::WindowsCreateStringReference(kClass, ARRAYSIZE(kClass) - 1,
                                               &header, &name)) &&
      SUCCEEDED(::RoActivateInstance(name, &instance))) {
    // UISettings exists on Windows 8.1, but IUISettings3 does not.
    instance.As(&settings);
  }
  return settings;
}

inline Palette ReadPalette(IUISettings3* settings) {
  Palette palette{};
  for (size_t i = 0; i < kColors.size(); ++i) {
    ABI::Windows::UI::Color color{};
    if (settings &&
        SUCCEEDED(settings->GetColorValue(kColors[i].type, &color))) {
      palette[i] = (static_cast<unsigned int>(color.A) << 24) |
                   (static_cast<unsigned int>(color.B) << 16) |
                   (static_cast<unsigned int>(color.G) << 8) | color.R;
    } else {
      palette[i] = 0xff000000 | ::GetSysColor(kColors[i].fallback);
    }
  }
  return palette;
}

// Only the server publishes a cache. Standalone previews can query independently.
inline std::mutex cache_mutex;
inline std::optional<Palette> cached_palette;

inline Palette Snapshot() {
  {
    std::lock_guard<std::mutex> guard(cache_mutex);
    if (cached_palette)
      return *cached_palette;
  }
  const RuntimeApartment apartment;
  return ReadPalette(OpenSettings().Get());
}

class Observer {
 public:
  Observer(HWND window, UINT message)
      : settings_(OpenSettings()), target_(std::make_shared<Target>(window)) {
    if (settings_) {
      using Event = ABI::Windows::Foundation::ITypedEventHandler<UISettings*,
                                                               IInspectable*>;
      auto callback = Microsoft::WRL::Callback<Event>(
          [target = target_, message](IUISettings*, IInspectable*) -> HRESULT {
            // WinRT may call this from a worker: never access Rime or render here.
            std::lock_guard<std::mutex> guard(target->mutex);
            if (target->window)
              ::PostMessageW(target->window, message, 0, 0);
            return S_OK;
          });
      if (callback)
        subscribed_ = SUCCEEDED(settings_->add_ColorValuesChanged(callback.Get(),
                                                                  &token_));
    }
    Refresh();
  }

  ~Observer() {
    {
      std::lock_guard<std::mutex> guard(target_->mutex);
      target_->window = nullptr;
    }
    if (subscribed_)
      settings_->remove_ColorValuesChanged(token_);
    std::lock_guard<std::mutex> guard(cache_mutex);
    cached_palette.reset();
  }

  Observer(const Observer&) = delete;
  Observer& operator=(const Observer&) = delete;

  bool Refresh() const {
    auto palette = ReadPalette(settings_.Get());
    std::lock_guard<std::mutex> guard(cache_mutex);
    if (cached_palette == palette)
      return false;
    cached_palette = palette;
    return true;
  }

 private:
  struct Target {
    explicit Target(HWND hwnd) : window(hwnd) {}
    HWND window;
    std::mutex mutex;
  };

  RuntimeApartment apartment_;
  ComPtr<IUISettings3> settings_;
  std::shared_ptr<Target> target_;
  EventRegistrationToken token_{};
  bool subscribed_ = false;
};

}  // namespace system_theme
}  // namespace weasel
