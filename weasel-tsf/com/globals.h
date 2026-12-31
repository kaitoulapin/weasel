/* Native DLL and TSF contracts */
#pragma once

#include <windows.h>

inline constexpr LANGID text_service_langid_hant =
    MAKELANGID(LANG_CHINESE, SUBLANG_CHINESE_TRADITIONAL);
inline constexpr LANGID text_service_langid_hongkong =
    MAKELANGID(LANG_CHINESE, SUBLANG_CHINESE_HONGKONG);
inline constexpr LANGID text_service_langid_macau =
    MAKELANGID(LANG_CHINESE, SUBLANG_CHINESE_MACAU);
inline constexpr LANGID text_service_langid_singapore =
    MAKELANGID(LANG_CHINESE, SUBLANG_CHINESE_SINGAPORE);
inline constexpr LANGID text_service_langid_hans =
    MAKELANGID(LANG_CHINESE, SUBLANG_CHINESE_SIMPLIFIED);

void dll_add_ref() noexcept;
void dll_release() noexcept;
[[nodiscard]] LONG dll_ref_count() noexcept;
void set_module_instance(HINSTANCE instance) noexcept;
[[nodiscard]] HINSTANCE module_instance() noexcept;

// Keep the module loaded until all of a COM object's members are destroyed.
class tsf_module_reference {
 public:
  tsf_module_reference() noexcept { dll_add_ref(); }
  ~tsf_module_reference() noexcept { dll_release(); }
  tsf_module_reference(const tsf_module_reference&) = delete;
  tsf_module_reference& operator=(const tsf_module_reference&) = delete;
  tsf_module_reference(tsf_module_reference&&) = delete;
  tsf_module_reference& operator=(tsf_module_reference&&) = delete;
};

extern const CLSID text_service_clsid;
extern const GUID profile_guid;
extern const GUID lang_bar_item_button_guid;
extern const GUID display_attribute_input_guid;
extern const GUID input_mode_guid;
