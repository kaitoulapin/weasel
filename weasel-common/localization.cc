module;
#include <windows.h>
#include <resource.h>
#include <cstdint>

module weasel.localization;
import std;

namespace weasel {
namespace {
extern "C" uint16_t weasel_native_language(const wchar_t* preference,
                                           uint16_t windows) noexcept;
extern "C" const wchar_t* weasel_native_text(uint16_t language,
                                             uint32_t key) noexcept;

}  // namespace

LANGID resolve_native_language(const wchar_t* preference,
                               LANGID windows) noexcept {
  return weasel_native_language(preference, windows);
}

// Read the user's preference only at UI initialization or menu creation.
// The lookup itself uses immutable UTF-16 storage generated from Fluent.
LANGID native_ui_language(HKEY root) {
  std::array<wchar_t, 4> preference{};
  DWORD size = sizeof(preference);
  const auto status =
      RegGetValueW(root, L"Software\\Rime\\Weasel", L"Language", RRF_RT_REG_SZ,
                   nullptr, preference.data(), &size);
  return resolve_native_language(status == ERROR_SUCCESS &&
                                         size == sizeof(preference) &&
                                         preference.back() == 0
                                     ? preference.data()
                                     : nullptr,
                                 GetUserDefaultUILanguage());
}

const wchar_t* native_text(LANGID language, native_message message) noexcept {
  return weasel_native_text(language, static_cast<uint32_t>(message));
}

const wchar_t* native_menu_text(LANGID language, UINT id, bool tsf) noexcept {
  switch (id) {
    case ID_WEASELTRAY_SETTINGS:
      return native_text(language, native_message::settings);
    case ID_WEASELTRAY_INPUT_SCHEMES:
      return native_text(language, native_message::input_schemes);
    case ID_WEASELTRAY_APPEARANCE:
      return native_text(language, native_message::appearance);
    case ID_WEASELTRAY_DICT_MANAGEMENT:
      return native_text(language, native_message::dictionary_manager);
    case ID_WEASELTRAY_SYNC:
      return native_text(language, native_message::sync);
    case ID_WEASELTRAY_USERCONFIG:
      return native_text(language, native_message::user_folder);
    case ID_WEASELTRAY_INSTALLDIR:
      return native_text(language, tsf ? native_message::program_folder_tsf
                                       : native_message::program_folder);
    case ID_WEASELTRAY_LOGDIR:
      return native_text(language, native_message::log_folder);
    case ID_WEASELTRAY_WIKI:
      return native_text(language, native_message::help);
    case ID_WEASELTRAY_FORUM:
      return native_text(language, native_message::forum);
    case ID_WEASELTRAY_CHECKUPDATE:
      return native_text(language, native_message::check_update);
    case ID_WEASELTRAY_DEPLOY:
      return native_text(language, native_message::deploy);
    case ID_WEASELTRAY_RERUN_SERVICE:
      return native_text(language, native_message::restart);
    case ID_WEASELTRAY_QUIT:
      return native_text(language,
                         tsf ? native_message::exit_tsf : native_message::exit);
    default:
      return nullptr;
  }
}

// Preserve command IDs, separators, default item and state. Win32 copies text
// into the menu; it never takes ownership of the catalog's static storage.
void localize_native_menu(HMENU menu, LANGID language, bool tsf) {
  const int count = GetMenuItemCount(menu);
  for (int i = 0; i < count; ++i) {
    const auto* text = native_menu_text(language, GetMenuItemID(menu, i), tsf);
    if (!text)
      continue;
    std::wstring mutable_text(text);
    MENUITEMINFOW item{sizeof(item)};
    item.fMask = MIIM_STRING;
    item.dwTypeData = mutable_text.data();
    SetMenuItemInfoW(menu, i, TRUE, &item);
  }
}

}  // namespace weasel
