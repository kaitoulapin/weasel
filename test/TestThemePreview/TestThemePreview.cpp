#include <windows.h>
#include <array>
#include <cstdint>
#include <iostream>

extern "C" __declspec(dllimport) void* weasel_preview_create(HWND editor,
                                                             HWND owner);
extern "C" __declspec(dllimport) int weasel_preview_update(
    void* handle,
    const char* yaml,
    const char* preset,
    const char* const* keys,
    const char* const* values,
    size_t count,
    uint32_t* resolved,
    size_t capacity);
extern "C" __declspec(dllimport) int weasel_preview_update_style(
    void* handle,
    const char* yaml,
    const char* preset,
    const char* const* keys,
    const char* const* values,
    size_t count,
    uint32_t* resolved,
    size_t capacity);
extern "C" __declspec(dllimport) void weasel_preview_destroy(void* handle);
extern "C" __declspec(dllimport) int weasel_preview_pick_color(
    uint32_t* result);

namespace {
constexpr char kConfig[] = R"(
style:
  font_face: Microsoft YaHei
  font_point: 14
  color_scheme: light
  layout:
    type: horizontal
preset_color_schemes:
  light:
    name: Light
    color_format: rgba
    back_color: 0x112233FF
    text_color: 0x000000FF
  other:
    name: Other
    back_color: 0xFF010203
    text_color: 0xFFFFFFFF
)";

bool Check(bool condition, const char* message) {
  if (!condition)
    std::cerr << message << '\n';
  return condition;
}
}  // namespace

int main() {
  HWND editor = CreateWindowExW(0, L"STATIC", L"Preview fixture", WS_OVERLAPPED,
                                100, 200, 640, 480, nullptr, nullptr,
                                GetModuleHandleW(nullptr), nullptr);
  if (!Check(editor != nullptr, "could not create hidden test owner"))
    return 1;
  bool ok = Check(weasel_preview_pick_color(nullptr) == -1,
                  "picker accepted null output buffer");
  for (int i = 0; i < 2; ++i) {
    void* preview = weasel_preview_create(editor, nullptr);
    if (!Check(preview != nullptr, "could not create preview")) {
      ok = false;
      break;
    }
    std::array<uint32_t, 22> colors{};
    ok &=
        Check(weasel_preview_update(preview, kConfig, "light", nullptr, nullptr,
                                    0, colors.data(), colors.size()) != 0,
              "base preview failed");
    ok &=
        Check(colors[0] == 0xff332211, "RGBA background resolved incorrectly");
    const char* key[] = {"back_color"};
    const char* value[] = {"0xABCDEF80"};
    ok &= Check(weasel_preview_update(preview, kConfig, "light", key, value, 1,
                                      colors.data(), colors.size()) != 0,
                "draft preview failed");
    ok &= Check(colors[0] == 0x80efcdab, "draft alpha/channel order wrong");
    ok &=
        Check(weasel_preview_update(preview, kConfig, "light", nullptr, nullptr,
                                    0, colors.data(), colors.size()) != 0 &&
                  colors[0] == 0xff332211,
              "revert did not restore original");
    ok &=
        Check(weasel_preview_update(preview, kConfig, "other", nullptr, nullptr,
                                    0, colors.data(), colors.size()) != 0 &&
                  colors[0] == 0xff010203,
              "editing inactive preset failed");
    const char* invalid[] = {"style/font_point"};
    ok &= Check(!weasel_preview_update(preview, kConfig, "light", invalid,
                                       value, 1, colors.data(), colors.size()),
                "invalid key accepted");
    const char* style_keys[] = {"style/layout/type", "style/layout/border",
                                "style/inline_preedit"};
    const char* style_values[] = {"horizontal", "3", "true"};
    ok &= Check(weasel_preview_update_style(
                    preview, kConfig, "light", style_keys, style_values, 3,
                    colors.data(), colors.size()) != 0 &&
                    colors[0] == 0xff332211,
                "global style preview changed the preset color or rejected a "
                "valid style");
    const char* forbidden[] = {"style/color_scheme"};
    const char* other[] = {"other"};
    ok &= Check(
        !weasel_preview_update_style(preview, kConfig, "light", forbidden,
                                     other, 1, colors.data(), colors.size()),
        "global preview accepted theme selection");
    const char* label_key[] = {"style/label_format"};
    const char* invalid_label[] = {"%n"};
    ok &= Check(!weasel_preview_update_style(preview, kConfig, "light",
                                             label_key, invalid_label, 1,
                                             colors.data(), colors.size()),
                "global preview accepted an unsafe label format");
    weasel_preview_destroy(preview);
  }
  DestroyWindow(editor);
  return ok ? 0 : 1;
}
