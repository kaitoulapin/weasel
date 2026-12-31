module;
#include <windows.h>
#include <msctf.h>
#include <wil/com.h>
#include <objbase.h>
#include "globals.h"

module weasel.tsf.registration;

import std;
import weasel.system;

namespace {
constexpr auto languages =
    std::array{text_service_langid_hans, text_service_langid_hant,
               text_service_langid_hongkong, text_service_langid_macau,
               text_service_langid_singapore};
constexpr auto profile_names = std::array<std::wstring_view, languages.size()>{
    L"hans", L"hant", L"hongkong", L"macau", L"singapore"};
constexpr ULONG text_service_icon_index = 0;
const auto supported_categories =
    std::array{GUID_TFCAT_CATEGORY_OF_TIP,
               GUID_TFCAT_TIP_KEYBOARD,
               GUID_TFCAT_TIPCAP_SECUREMODE,
               GUID_TFCAT_TIPCAP_UIELEMENTENABLED,
               GUID_TFCAT_TIPCAP_INPUTMODECOMPARTMENT,
               GUID_TFCAT_TIPCAP_COMLESS,
               GUID_TFCAT_TIPCAP_WOW16,
               GUID_TFCAT_TIPCAP_IMMERSIVESUPPORT,
               GUID_TFCAT_TIPCAP_SYSTRAYSUPPORT,
               GUID_TFCAT_PROP_AUDIODATA,
               GUID_TFCAT_PROP_INKDATA,
               GUID_TFCAT_PROPSTYLE_CUSTOM,
               GUID_TFCAT_PROPSTYLE_STATIC,
               GUID_TFCAT_PROPSTYLE_STATICCOMPACT,
               GUID_TFCAT_DISPLAYATTRIBUTEPROVIDER,
               GUID_TFCAT_DISPLAYATTRIBUTEPROPERTY};
}  // namespace

BOOL register_profiles() {
  wil::com_ptr_nothrow<ITfInputProcessorProfileMgr> profile_manager;
  if (FAILED(CoCreateInstance(CLSID_TF_InputProcessorProfiles, nullptr,
                              CLSCTX_ALL, IID_ITfInputProcessorProfileMgr,
                              profile_manager.put_void())))
    return FALSE;
  constexpr DWORD profile_buffer_length = 100;
  std::array<wchar_t, profile_buffer_length> profile_buffer{};
  const auto size = GetEnvironmentVariableW(
      L"TEXTSERVICE_PROFILE", profile_buffer.data(), profile_buffer_length);
  const std::wstring_view profile =
      size > 0 && size < profile_buffer.size()
          ? std::wstring_view(profile_buffer.data(), size)
          : std::wstring_view{};
  const auto selected = std::ranges::find(profile_names, profile);
  const auto selected_index = selected == profile_names.end()
                                  ? std::size_t{0}
                                  : static_cast<std::size_t>(std::distance(
                                        profile_names.begin(), selected));
  const auto description = weasel::ime_display_name();
  const auto icon = weasel::module_file_path(module_instance());
  if (icon.empty())
    return FALSE;
  for (std::size_t i = 0; i < languages.size(); ++i) {
    // RegisterProfile expects WCHAR character counts, not byte counts.
    if (FAILED(profile_manager->RegisterProfile(
            text_service_clsid, languages.at(i), profile_guid,
            description.c_str(), static_cast<ULONG>(description.size()),
            icon.c_str(), static_cast<ULONG>(icon.native().size()),
            text_service_icon_index, nullptr, 0, i == selected_index, 0)))
      return FALSE;
  }
  return TRUE;
}

void unregister_profiles() {
  wil::com_ptr_nothrow<ITfInputProcessorProfileMgr> profile_manager;
  if (FAILED(CoCreateInstance(CLSID_TF_InputProcessorProfiles, nullptr,
                              CLSCTX_ALL, IID_ITfInputProcessorProfileMgr,
                              profile_manager.put_void())))
    return;
  for (const auto language : languages)
    profile_manager->UnregisterProfile(text_service_clsid, language,
                                       profile_guid, 0);
}

BOOL register_categories() {
  wil::com_ptr_nothrow<ITfCategoryMgr> category_manager;
  if (FAILED(CoCreateInstance(CLSID_TF_CategoryMgr, nullptr,
                              CLSCTX_INPROC_SERVER, IID_ITfCategoryMgr,
                              category_manager.put_void())))
    return FALSE;
  for (const auto& guid : supported_categories)
    if (FAILED(category_manager->RegisterCategory(text_service_clsid, guid,
                                                  text_service_clsid)))
      return FALSE;
  return TRUE;
}

void unregister_categories() {
  wil::com_ptr_nothrow<ITfCategoryMgr> category_manager;
  if (FAILED(CoCreateInstance(CLSID_TF_CategoryMgr, nullptr,
                              CLSCTX_INPROC_SERVER, IID_ITfCategoryMgr,
                              category_manager.put_void())))
    return;
  for (const auto& guid : supported_categories)
    category_manager->UnregisterCategory(text_service_clsid, guid,
                                         text_service_clsid);
}

BOOL register_server() {
  auto dll = weasel::module_file_path(module_instance());
  if (dll.empty())
    return FALSE;
#ifdef _M_ARM64
  // ARM64X forwards to the architecture-specific DLL; register the wrapper.
  dll = dll.parent_path() / L"weasel.dll";
#endif
  return weasel::register_inproc_com_class(HKEY_CLASSES_ROOT,
                                           text_service_clsid, dll, L"Weasel",
                                           L"Apartment") == ERROR_SUCCESS;
}

void unregister_server() {
  weasel::unregister_inproc_com_class(HKEY_CLASSES_ROOT, text_service_clsid);
}
