/* Global definitions */
#pragma once

#include <windows.h>
#include <WeaselConstants.h>

#define TEXTSERVICE_LANGID_HANT \
  MAKELANGID(LANG_CHINESE, SUBLANG_CHINESE_TRADITIONAL)
#define TEXTSERVICE_LANGID_HONGKONG \
  MAKELANGID(LANG_CHINESE, SUBLANG_CHINESE_HONGKONG)
#define TEXTSERVICE_LANGID_MACAU MAKELANGID(LANG_CHINESE, SUBLANG_CHINESE_MACAU)
#define TEXTSERVICE_LANGID_SINGAPORE \
  MAKELANGID(LANG_CHINESE, SUBLANG_CHINESE_SINGAPORE)
#define TEXTSERVICE_LANGID_HANS \
  MAKELANGID(LANG_CHINESE, SUBLANG_CHINESE_SIMPLIFIED)

#define TEXTSERVICE_DESC_A WEASEL_CODE_NAME
#define TEXTSERVICE_MODEL "Apartment"

#define TEXTSERVICE_ICON_INDEX 0

void DllAddRef();
void DllRelease();

// Keep the module loaded until all of a COM object's members are destroyed.
class TsfModuleReference {
 public:
  TsfModuleReference() { DllAddRef(); }
  ~TsfModuleReference() { DllRelease(); }
  TsfModuleReference(const TsfModuleReference&) = delete;
  TsfModuleReference& operator=(const TsfModuleReference&) = delete;
};

extern HINSTANCE g_hInst;

extern LONG g_cRefDll;

extern const CLSID c_clsidTextService;

extern const GUID c_guidProfile;

extern const GUID c_guidLangBarItemButton;

extern const GUID c_guidDisplayAttributeInput;

extern const GUID GUID_LBI_INPUTMODE;
