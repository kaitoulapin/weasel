module;
#include "../com/globals.h"
#include <ipc/model.h>
#include "../diagnostics/composition_trace.h"
#include <windows.h>
#include <msctf.h>
#include <wil/com.h>
#include <cassert>
#include <oleauto.h>
#include <olectl.h>
#include <resource.h>
#include <wil/resource.h>
#include <shellapi.h>

module weasel.tsf;
import weasel.tsf.ipc_client;
import :service;
import :candidate;
import :language_bar;

import std;
import weasel.process;
import weasel.system;
import weasel.config_menu;
import weasel.localization;

static const DWORD LANGBARITEMSINK_COOKIE = 0x42424242;

static void HMENU2ITfMenu(HMENU hMenu, ITfMenu* pTfMenu) {
  /* NOTE: Only limited functions are supported */
  int N = GetMenuItemCount(hMenu);
  for (int i = 0; i < N; i++) {
    MENUITEMINFO mii;
    mii.cbSize = sizeof(MENUITEMINFO);
    mii.fMask = MIIM_FTYPE | MIIM_ID | MIIM_STRING;
    mii.dwTypeData = NULL;
    if (GetMenuItemInfo(hMenu, i, TRUE, &mii)) {
      UINT id = mii.wID;
      if (mii.fType == MFT_SEPARATOR)
        pTfMenu->AddMenuItem(id, TF_LBMENUF_SEPARATOR, NULL, NULL, NULL, 0,
                             NULL);
      else if (mii.fType == MFT_STRING) {
        mii.dwTypeData = (LPWSTR)malloc(sizeof(WCHAR) * (mii.cch + 1));
        mii.cch++;
        if (GetMenuItemInfo(hMenu, i, TRUE, &mii))
          pTfMenu->AddMenuItem(id, 0, NULL, NULL, mii.dwTypeData, mii.cch,
                               NULL);
        free(mii.dwTypeData);
      }
    }
  }
}

static LPCWSTR GetWeaselRegName() {
  LPCWSTR WEASEL_REG_NAME_;
  if (weasel::is_wow64())
    WEASEL_REG_NAME_ = L"Software\\WOW6432Node\\Rime\\Weasel";
  else
    WEASEL_REG_NAME_ = L"Software\\Rime\\Weasel";

  return WEASEL_REG_NAME_;
}

static HMENU LoadLanguageBarMenu() {
  HMENU menu = LoadMenuW(g_hInst, MAKEINTRESOURCE(IDR_MENU_POPUP));
  if (!menu)
    return nullptr;
  std::wstring dir;
  weasel::read_registry_string(HKEY_LOCAL_MACHINE, GetWeaselRegName(),
                               L"WeaselRoot", dir);
  weasel::localize_native_menu(GetSubMenu(menu, 0),
                               weasel::native_ui_language(), true);
  weasel::prune_config_menu(GetSubMenu(menu, 0), dir);
  return menu;
}

static bool open(const std::wstring& path) {
  return (uintptr_t)ShellExecuteW(NULL, L"open", path.c_str(), NULL, NULL,
                                  SW_SHOWNORMAL) > 32;
}

CLangBarItemButton::CLangBarItemButton(WeaselTSF* pTextService,
                                       REFGUID guid,
                                       CCandidateList* candidate)
    : _pTextService(pTextService),
      _candidate(candidate),
      _status(0),
      _style(candidate->style()),
      _current_schema_zhung_icon(),
      _current_schema_ascii_icon() {
  _pLangBarItemSink = nullptr;
  _cRef = 1;
  _guid = guid;
  ascii_mode = false;
  const auto language = weasel::native_ui_language();
  _localized_label =
      weasel::native_text(language, weasel::native_message::lang_bar_label);
  _localized_tooltip =
      weasel::native_text(language, weasel::native_message::lang_bar_tooltip);
}

CLangBarItemButton::~CLangBarItemButton() = default;

STDMETHODIMP CLangBarItemButton::QueryInterface(REFIID riid, void** ppvObject) {
  if (ppvObject == NULL)
    return E_INVALIDARG;

  *ppvObject = NULL;
  if (IsEqualIID(riid, IID_IUnknown) || IsEqualIID(riid, IID_ITfLangBarItem) ||
      IsEqualIID(riid, IID_ITfLangBarItemButton))
    *ppvObject = (ITfLangBarItemButton*)this;
  else if (IsEqualIID(riid, IID_ITfSource))
    *ppvObject = (ITfSource*)this;

  if (*ppvObject) {
    AddRef();
    return S_OK;
  }
  return E_NOINTERFACE;
}

STDMETHODIMP_(ULONG) CLangBarItemButton::AddRef() {
  return ++_cRef;
}

STDMETHODIMP_(ULONG) CLangBarItemButton::Release() {
  LONG cr = --_cRef;
  assert(_cRef >= 0);
  if (_cRef == 0)
    delete this;
  return cr;
}

STDMETHODIMP CLangBarItemButton::GetInfo(TF_LANGBARITEMINFO* pInfo) {
  pInfo->clsidService = c_clsidTextService;
  pInfo->guidItem = _guid;
  pInfo->dwStyle = TF_LBI_STYLE_BTN_BUTTON | TF_LBI_STYLE_BTN_MENU |
                   TF_LBI_STYLE_SHOWNINTRAY;
  pInfo->ulSort = 1;
  wcsncpy_s(pInfo->szDescription, _countof(pInfo->szDescription),
            _localized_label, _TRUNCATE);
  return S_OK;
}

STDMETHODIMP CLangBarItemButton::GetStatus(DWORD* pdwStatus) {
  *pdwStatus = _status;
  return S_OK;
}

STDMETHODIMP CLangBarItemButton::Show(BOOL fShow) {
  SetLangbarStatus(TF_LBI_STATUS_HIDDEN, fShow ? FALSE : TRUE);
  return S_OK;
}

STDMETHODIMP CLangBarItemButton::GetTooltipString(BSTR* pbstrToolTip) {
  *pbstrToolTip = SysAllocString(_localized_tooltip);

  return (*pbstrToolTip == NULL) ? E_OUTOFMEMORY : S_OK;
}

STDMETHODIMP CLangBarItemButton::OnClick(TfLBIClick click,
                                         POINT pt,
                                         const RECT* prcArea) {
  if (!_pTextService || !_pTextService->IsActive())
    return S_OK;
  const wil::com_ptr_nothrow<WeaselTSF> owner(_pTextService);
  if (click == TF_LBI_CLK_LEFT) {
    owner->_HandleLangBarMenuSelect(ascii_mode ? ID_WEASELTRAY_DISABLE_ASCII
                                               : ID_WEASELTRAY_ENABLE_ASCII);
    ascii_mode = !ascii_mode;
    if (auto sink = _pLangBarItemSink) {
      sink->OnUpdate(TF_LBI_STATUS | TF_LBI_ICON);
    }
  } else if (click == TF_LBI_CLK_RIGHT) {
    /* Open menu */
    HWND hwnd = owner->_GetFocusedContextWindow();
    if (hwnd != NULL) {
      HMENU menu = LoadLanguageBarMenu();
      if (!menu)
        return E_FAIL;
      HMENU popupMenu = GetSubMenu(menu, 0);
      UINT wID = TrackPopupMenuEx(
          popupMenu, TPM_NONOTIFY | TPM_RETURNCMD | TPM_HORPOSANIMATION, pt.x,
          pt.y, hwnd, NULL);
      DestroyMenu(menu);
      if (_pTextService && owner->IsActive())
        owner->_HandleLangBarMenuSelect(wID);
    }
  }
  return S_OK;
}

STDMETHODIMP CLangBarItemButton::InitMenu(ITfMenu* pMenu) {
  HMENU menu = LoadLanguageBarMenu();
  if (!menu)
    return E_FAIL;
  HMENU popupMenu = GetSubMenu(menu, 0);
  HMENU2ITfMenu(popupMenu, pMenu);
  DestroyMenu(menu);
  return S_OK;
}

STDMETHODIMP CLangBarItemButton::OnMenuSelect(UINT wID) {
  if (_pTextService && _pTextService->IsActive()) {
    const wil::com_ptr_nothrow<WeaselTSF> owner(_pTextService);
    owner->_HandleLangBarMenuSelect(wID);
  }
  return S_OK;
}

STDMETHODIMP CLangBarItemButton::GetIcon(HICON* phIcon) {
  if (ascii_mode) {
    if (_style.current_ascii_icon.empty())
      *phIcon = (HICON)LoadImageW(g_hInst, MAKEINTRESOURCEW(IDI_EN), IMAGE_ICON,
                                  GetSystemMetrics(SM_CXSMICON),
                                  GetSystemMetrics(SM_CYSMICON), LR_SHARED);
    else
      *phIcon =
          (HICON)LoadImageW(NULL, _style.current_ascii_icon.c_str(), IMAGE_ICON,
                            GetSystemMetrics(SM_CXSMICON),
                            GetSystemMetrics(SM_CYSMICON), LR_LOADFROMFILE);
  } else {
    if (_style.current_zhung_icon.empty())
      *phIcon = (HICON)LoadImageW(g_hInst, MAKEINTRESOURCEW(IDI_ZH), IMAGE_ICON,
                                  GetSystemMetrics(SM_CXSMICON),
                                  GetSystemMetrics(SM_CYSMICON), LR_SHARED);
    else
      *phIcon =
          (HICON)LoadImageW(NULL, _style.current_zhung_icon.c_str(), IMAGE_ICON,
                            GetSystemMetrics(SM_CXSMICON),
                            GetSystemMetrics(SM_CYSMICON), LR_LOADFROMFILE);
  }
  return (*phIcon == NULL) ? E_FAIL : S_OK;
}

STDMETHODIMP CLangBarItemButton::GetText(BSTR* pbstrText) {
  *pbstrText = SysAllocString(_localized_label);
  return (*pbstrText == NULL) ? E_OUTOFMEMORY : S_OK;
}

STDMETHODIMP CLangBarItemButton::AdviseSink(REFIID riid,
                                            IUnknown* punk,
                                            DWORD* pdwCookie) {
  if (!_pTextService)
    return CONNECT_E_NOCONNECTION;
  if (!IsEqualIID(riid, IID_ITfLangBarItemSink))
    return CONNECT_E_CANNOTCONNECT;
  if (_pLangBarItemSink != nullptr)
    return CONNECT_E_ADVISELIMIT;

  if (punk->QueryInterface(IID_ITfLangBarItemSink,
                           _pLangBarItemSink.put_void()) != S_OK) {
    _pLangBarItemSink = nullptr;
    return E_NOINTERFACE;
  }
  *pdwCookie = LANGBARITEMSINK_COOKIE;
  return S_OK;
}

STDMETHODIMP CLangBarItemButton::UnadviseSink(DWORD dwCookie) {
  if (dwCookie != LANGBARITEMSINK_COOKIE || _pLangBarItemSink == nullptr)
    return CONNECT_E_NOCONNECTION;
  _pLangBarItemSink = nullptr;
  return S_OK;
}

void CLangBarItemButton::UpdateWeaselStatus(weasel::ipc_status stat) {
  if (stat.ascii_mode != ascii_mode) {
    ascii_mode = stat.ascii_mode;
  }
  if (_current_schema_zhung_icon != _style.current_zhung_icon) {
    _current_schema_zhung_icon = _style.current_zhung_icon;
  }
  if (_current_schema_ascii_icon != _style.current_ascii_icon) {
    _current_schema_ascii_icon = _style.current_ascii_icon;
  }
  if (auto sink = _pLangBarItemSink) {
    sink->OnUpdate(TF_LBI_STATUS | TF_LBI_ICON);
  }
}

void CLangBarItemButton::SetLangbarStatus(DWORD dwStatus, BOOL fSet) {
  BOOL isChange = FALSE;

  if (fSet) {
    if (!(_status & dwStatus)) {
      _status |= dwStatus;
      isChange = TRUE;
    }
  } else {
    if (_status & dwStatus) {
      _status &= ~dwStatus;
      isChange = TRUE;
    }
  }

  if (auto sink = _pLangBarItemSink; isChange && sink) {
    sink->OnUpdate(TF_LBI_STATUS | TF_LBI_ICON);
  }

  return;
}

std::wstring WeaselTSF::_GetRootDir() {
  std::wstring dir{};
  weasel::read_registry_string(HKEY_LOCAL_MACHINE, GetWeaselRegName(),
                               L"WeaselRoot", dir);
  return dir;
}

void WeaselTSF::_HandleLangBarMenuSelect(UINT wID) {
  if (!IsActive())
    return;
  std::wstring dir{};
  switch (wID) {
    case ID_WEASELTRAY_RERUN_SERVICE:
    case ID_WEASELTRAY_INSTALLDIR:
      if (weasel::read_registry_string(HKEY_LOCAL_MACHINE, GetWeaselRegName(),
                                       L"WeaselRoot", dir) == ERROR_SUCCESS) {
        if (wID == ID_WEASELTRAY_RERUN_SERVICE) {
          weasel::launch_local_program(dir, L"WeaselServer.exe");
        } else
          open(dir);
      }
      break;
    case ID_WEASELTRAY_USERCONFIG:
      if (FAILED(weasel::read_registry_string(HKEY_CURRENT_USER,
                                              L"Software\\Rime\\Weasel",
                                              L"RimeUserDir", dir)) ||
          dir.empty()) {
        WCHAR _path[MAX_PATH] = {0};
        ExpandEnvironmentStringsW(L"%AppData%\\Rime", _path, _countof(_path));
        dir = std::wstring(_path);
      }
      if (!dir.empty() && std::filesystem::exists(dir))
        open(dir);
      else
        MessageBoxW(NULL,
                    (std::wstring(weasel::native_text(
                         weasel::native_ui_language(),
                         weasel::native_message::not_found)) +
                     dir)
                        .c_str(),
                    L"RimeUserDir", MB_ICONERROR | MB_OK);
      break;
    case ID_WEASELTRAY_LOGDIR:
      open(weasel::log_path().wstring());
      break;
    case ID_WEASELTRAY_WIKI:
      open(L"https://rime.im/docs/");
      break;
    case ID_WEASELTRAY_FORUM:
      open(L"https://rime.im/discuss/");
      break;
    default:
      m_client.TrayCommand(wID);
      break;
  }
}

HWND WeaselTSF::_GetFocusedContextWindow() {
  if (!IsActive())
    return nullptr;
  HWND hwnd = NULL;
  ITfDocumentMgr* pDocMgr;
  if (_pThreadMgr->GetFocus(&pDocMgr) == S_OK && pDocMgr != NULL) {
    ITfContext* pContext;
    if (pDocMgr->GetTop(&pContext) == S_OK && pContext != NULL) {
      ITfContextView* pContextView;
      if (pContext->GetActiveView(&pContextView) == S_OK &&
          pContextView != NULL) {
        pContextView->GetWnd(&hwnd);
        pContextView->Release();
      }
      pContext->Release();
    }
    pDocMgr->Release();
  }

  if (hwnd == NULL) {
    HWND hwndForeground = GetForegroundWindow();
    if (GetWindowThreadProcessId(hwndForeground, NULL) == GetCurrentThreadId())
      hwnd = hwndForeground;
  }

  return hwnd;
}

BOOL WeaselTSF::_InitLanguageBar() {
  wil::com_ptr_nothrow<ITfLangBarItemMgr> manager;
  if (_pThreadMgr->QueryInterface(manager.put()) != S_OK)
    return FALSE;
  wil::com_ptr_nothrow<CLangBarItemButton> button;
  button.attach(new CLangBarItemButton(this, c_guidInputMode, _cand.get()));
  // TSF may query and advise the button during AddItem.
  if (manager->AddItem(button.get()) != S_OK) {
    button->DetachOwner();
    button->ClearSink();
    return FALSE;
  }
  if (!IsActive()) {
    button->DetachOwner();
    manager->RemoveItem(button.get());
    button->ClearSink();
    return FALSE;
  }
  _langBarManager = std::move(manager);
  _pLangBarButton = button;
  button->Show(TRUE);
  return TRUE;
}

void WeaselTSF::_UninitLanguageBar() {
  auto button = std::move(_pLangBarButton);
  auto manager = std::move(_langBarManager);
  if (!button)
    return;
  button->DetachOwner();
  if (manager)
    manager->RemoveItem(button.get());
  button->ClearSink();
}

void WeaselTSF::_UpdateLanguageBar(weasel::ipc_status stat) {
  if (!_pLangBarButton)
    return;
  auto button = _pLangBarButton;
  DWORD flags = 0;
  _GetCompartmentDWORD(flags, GUID_COMPARTMENT_KEYBOARD_INPUTMODE_CONVERSION);
  if (stat.ascii_mode)
    flags &= (~TF_CONVERSIONMODE_NATIVE);
  else
    flags |= TF_CONVERSIONMODE_NATIVE;
  if (stat.full_shape)
    flags |= TF_CONVERSIONMODE_FULLSHAPE;
  else
    flags &= (~TF_CONVERSIONMODE_FULLSHAPE);
  _SetCompartmentDWORD(flags, GUID_COMPARTMENT_KEYBOARD_INPUTMODE_CONVERSION);

  if (IsActive() && _pLangBarButton == button)
    button->UpdateWeaselStatus(stat);
}

void WeaselTSF::_ShowLanguageBar(BOOL show) {
  if (!_pLangBarButton)
    return;
  _pLangBarButton->Show(show);
}

void WeaselTSF::_EnableLanguageBar(BOOL enable) {
  if (!_pLangBarButton)
    return;
  _pLangBarButton->SetLangbarStatus(TF_LBI_STATUS_DISABLED, !enable);
}
