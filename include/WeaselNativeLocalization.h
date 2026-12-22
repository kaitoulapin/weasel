#pragma once
#include <windows.h>
#include <cstdint>
#include <resource.h>

namespace weasel {

enum class NativeMessage : uint32_t {
#define NATIVE_MESSAGE(name, id) name,
#include "../rust/weasel-core/native-messages.inc"
#undef NATIVE_MESSAGE
};

extern "C" uint16_t weasel_native_language(const wchar_t* preference,
                                           uint16_t windows) noexcept;
extern "C" const wchar_t* weasel_native_text(uint16_t language,
                                             uint32_t key) noexcept;

// Read the user's preference only at UI initialization or menu creation.
// The lookup itself uses immutable UTF-16 storage generated from Fluent.
inline LANGID NativeUiLanguage(HKEY root = HKEY_CURRENT_USER) {
  wchar_t preference[4]{};
  DWORD size = sizeof(preference);
  const auto status = RegGetValueW(root, L"Software\\Rime\\Weasel", L"Language",
                                   RRF_RT_REG_SZ, nullptr, preference, &size);
  return weasel_native_language(status == ERROR_SUCCESS &&
                                        size == sizeof(preference) &&
                                        preference[3] == 0
                                    ? preference
                                    : nullptr,
                                GetUserDefaultUILanguage());
}

inline const wchar_t* NativeText(LANGID language, NativeMessage message) {
  return weasel_native_text(language, static_cast<uint32_t>(message));
}

inline const wchar_t* NativeMenuText(LANGID language, UINT id, bool tsf) {
  using M = NativeMessage;
  switch (id) {
    case ID_WEASELTRAY_SETTINGS:
      return NativeText(language, M::Settings);
    case ID_WEASELTRAY_INPUT_SCHEMES:
      return NativeText(language, M::InputSchemes);
    case ID_WEASELTRAY_APPEARANCE:
      return NativeText(language, M::Appearance);
    case ID_WEASELTRAY_DICT_MANAGEMENT:
      return NativeText(language, M::DictionaryManager);
    case ID_WEASELTRAY_SYNC:
      return NativeText(language, M::Sync);
    case ID_WEASELTRAY_USERCONFIG:
      return NativeText(language, M::UserFolder);
    case ID_WEASELTRAY_INSTALLDIR:
      return NativeText(language, tsf ? M::ProgramFolderTsf : M::ProgramFolder);
    case ID_WEASELTRAY_LOGDIR:
      return NativeText(language, M::LogFolder);
    case ID_WEASELTRAY_WIKI:
      return NativeText(language, M::Help);
    case ID_WEASELTRAY_FORUM:
      return NativeText(language, M::Forum);
    case ID_WEASELTRAY_CHECKUPDATE:
      return NativeText(language, M::CheckUpdate);
    case ID_WEASELTRAY_DEPLOY:
      return NativeText(language, M::Deploy);
    case ID_WEASELTRAY_RERUN_SERVICE:
      return NativeText(language, M::Restart);
    case ID_WEASELTRAY_QUIT:
      return NativeText(language, tsf ? M::ExitTsf : M::Exit);
    default:
      return nullptr;
  }
}

// Preserve command IDs, separators, default item and state. Win32 copies text
// into the menu; it never takes ownership of the catalog's static storage.
inline void LocalizeNativeMenu(HMENU menu, LANGID language, bool tsf) {
  const int count = GetMenuItemCount(menu);
  for (int i = 0; i < count; ++i) {
    const auto* text = NativeMenuText(language, GetMenuItemID(menu, i), tsf);
    if (!text)
      continue;
    MENUITEMINFOW item{sizeof(item)};
    item.fMask = MIIM_STRING;
    item.dwTypeData = const_cast<wchar_t*>(text);
    SetMenuItemInfoW(menu, i, TRUE, &item);
  }
}

}  // namespace weasel
