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
  HMENU menu = LoadMenuW(module_instance(), MAKEINTRESOURCE(IDR_MENU_POPUP));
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

tsf_lang_bar_item_button::tsf_lang_bar_item_button(
    tsf_service* pTextService,
    REFGUID guid,
    tsf_candidate_list* candidate)
    : _pTextService(pTextService),
      _candidate(candidate),
      status_(0),
      _style(candidate->style()),
      _current_schema_zhung_icon(),
      _current_schema_ascii_icon() {
  _pLangBarItemSink = nullptr;
  ref_count_ = 1;
  _guid = guid;
  ascii_mode = false;
  const auto language = weasel::native_ui_language();
  _localized_label =
      weasel::native_text(language, weasel::native_message::lang_bar_label);
  _localized_tooltip =
      weasel::native_text(language, weasel::native_message::lang_bar_tooltip);
}

tsf_lang_bar_item_button::~tsf_lang_bar_item_button() = default;

STDMETHODIMP tsf_lang_bar_item_button::QueryInterface(REFIID riid,
                                                      void** ppvObject) {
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

STDMETHODIMP_(ULONG) tsf_lang_bar_item_button::AddRef() {
  return ++ref_count_;
}

STDMETHODIMP_(ULONG) tsf_lang_bar_item_button::Release() {
  LONG cr = --ref_count_;
  assert(ref_count_ >= 0);
  if (ref_count_ == 0)
    delete this;
  return cr;
}

STDMETHODIMP tsf_lang_bar_item_button::GetInfo(TF_LANGBARITEMINFO* pInfo) {
  pInfo->clsidService = text_service_clsid;
  pInfo->guidItem = _guid;
  pInfo->dwStyle = TF_LBI_STYLE_BTN_BUTTON | TF_LBI_STYLE_BTN_MENU |
                   TF_LBI_STYLE_SHOWNINTRAY;
  pInfo->ulSort = 1;
  wcsncpy_s(pInfo->szDescription, _countof(pInfo->szDescription),
            _localized_label, _TRUNCATE);
  return S_OK;
}

STDMETHODIMP tsf_lang_bar_item_button::GetStatus(DWORD* pdwStatus) {
  *pdwStatus = status_;
  return S_OK;
}

STDMETHODIMP tsf_lang_bar_item_button::Show(BOOL fShow) {
  SetLangbarStatus(TF_LBI_STATUS_HIDDEN, fShow ? FALSE : TRUE);
  return S_OK;
}

STDMETHODIMP tsf_lang_bar_item_button::GetTooltipString(BSTR* pbstrToolTip) {
  *pbstrToolTip = SysAllocString(_localized_tooltip);

  return (*pbstrToolTip == NULL) ? E_OUTOFMEMORY : S_OK;
}

STDMETHODIMP tsf_lang_bar_item_button::OnClick(TfLBIClick click,
                                               POINT pt,
                                               const RECT* prcArea) {
  if (!_pTextService || !_pTextService->is_active())
    return S_OK;
  const wil::com_ptr_nothrow<tsf_service> owner(_pTextService);
  if (click == TF_LBI_CLK_LEFT) {
    owner->handle_lang_bar_menu_select(ascii_mode ? ID_WEASELTRAY_DISABLE_ASCII
                                                  : ID_WEASELTRAY_ENABLE_ASCII);
    ascii_mode = !ascii_mode;
    if (auto sink = _pLangBarItemSink) {
      sink->OnUpdate(TF_LBI_STATUS | TF_LBI_ICON);
    }
  } else if (click == TF_LBI_CLK_RIGHT) {
    /* Open menu */
    HWND hwnd = owner->get_focused_context_window();
    if (hwnd != NULL) {
      HMENU menu = LoadLanguageBarMenu();
      if (!menu)
        return E_FAIL;
      HMENU popupMenu = GetSubMenu(menu, 0);
      UINT wID = TrackPopupMenuEx(
          popupMenu, TPM_NONOTIFY | TPM_RETURNCMD | TPM_HORPOSANIMATION, pt.x,
          pt.y, hwnd, NULL);
      DestroyMenu(menu);
      if (_pTextService && owner->is_active())
        owner->handle_lang_bar_menu_select(wID);
    }
  }
  return S_OK;
}

STDMETHODIMP tsf_lang_bar_item_button::InitMenu(ITfMenu* pMenu) {
  HMENU menu = LoadLanguageBarMenu();
  if (!menu)
    return E_FAIL;
  HMENU popupMenu = GetSubMenu(menu, 0);
  HMENU2ITfMenu(popupMenu, pMenu);
  DestroyMenu(menu);
  return S_OK;
}

STDMETHODIMP tsf_lang_bar_item_button::OnMenuSelect(UINT wID) {
  if (_pTextService && _pTextService->is_active()) {
    const wil::com_ptr_nothrow<tsf_service> owner(_pTextService);
    owner->handle_lang_bar_menu_select(wID);
  }
  return S_OK;
}

STDMETHODIMP tsf_lang_bar_item_button::GetIcon(HICON* phIcon) {
  if (ascii_mode) {
    if (_style.current_ascii_icon.empty())
      *phIcon = (HICON)LoadImageW(module_instance(), MAKEINTRESOURCEW(IDI_EN),
                                  IMAGE_ICON, GetSystemMetrics(SM_CXSMICON),
                                  GetSystemMetrics(SM_CYSMICON), LR_SHARED);
    else
      *phIcon =
          (HICON)LoadImageW(NULL, _style.current_ascii_icon.c_str(), IMAGE_ICON,
                            GetSystemMetrics(SM_CXSMICON),
                            GetSystemMetrics(SM_CYSMICON), LR_LOADFROMFILE);
  } else {
    if (_style.current_zhung_icon.empty())
      *phIcon = (HICON)LoadImageW(module_instance(), MAKEINTRESOURCEW(IDI_ZH),
                                  IMAGE_ICON, GetSystemMetrics(SM_CXSMICON),
                                  GetSystemMetrics(SM_CYSMICON), LR_SHARED);
    else
      *phIcon =
          (HICON)LoadImageW(NULL, _style.current_zhung_icon.c_str(), IMAGE_ICON,
                            GetSystemMetrics(SM_CXSMICON),
                            GetSystemMetrics(SM_CYSMICON), LR_LOADFROMFILE);
  }
  return (*phIcon == NULL) ? E_FAIL : S_OK;
}

STDMETHODIMP tsf_lang_bar_item_button::GetText(BSTR* pbstrText) {
  *pbstrText = SysAllocString(_localized_label);
  return (*pbstrText == NULL) ? E_OUTOFMEMORY : S_OK;
}

STDMETHODIMP tsf_lang_bar_item_button::AdviseSink(REFIID riid,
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

STDMETHODIMP tsf_lang_bar_item_button::UnadviseSink(DWORD dwCookie) {
  if (dwCookie != LANGBARITEMSINK_COOKIE || _pLangBarItemSink == nullptr)
    return CONNECT_E_NOCONNECTION;
  _pLangBarItemSink = nullptr;
  return S_OK;
}

void tsf_lang_bar_item_button::UpdateWeaselStatus(weasel::ipc_status stat) {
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

void tsf_lang_bar_item_button::SetLangbarStatus(DWORD dwStatus, BOOL fSet) {
  BOOL isChange = FALSE;

  if (fSet) {
    if (!(status_ & dwStatus)) {
      status_ |= dwStatus;
      isChange = TRUE;
    }
  } else {
    if (status_ & dwStatus) {
      status_ &= ~dwStatus;
      isChange = TRUE;
    }
  }

  if (auto sink = _pLangBarItemSink; isChange && sink) {
    sink->OnUpdate(TF_LBI_STATUS | TF_LBI_ICON);
  }

  return;
}

std::wstring tsf_service::get_root_dir() {
  std::wstring dir{};
  weasel::read_registry_string(HKEY_LOCAL_MACHINE, GetWeaselRegName(),
                               L"WeaselRoot", dir);
  return dir;
}

void tsf_service::handle_lang_bar_menu_select(UINT wID) {
  if (!is_active())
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
      client_.tray_command(wID);
      break;
  }
}

HWND tsf_service::get_focused_context_window() {
  if (!is_active())
    return nullptr;
  HWND hwnd = NULL;
  ITfDocumentMgr* pDocMgr;
  if (thread_mgr_->GetFocus(&pDocMgr) == S_OK && pDocMgr != NULL) {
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

BOOL tsf_service::init_language_bar() {
  wil::com_ptr_nothrow<ITfLangBarItemMgr> manager;
  if (thread_mgr_->QueryInterface(manager.put()) != S_OK)
    return FALSE;
  wil::com_ptr_nothrow<tsf_lang_bar_item_button> button;
  button.attach(new tsf_lang_bar_item_button(this, input_mode_guid,
                                             candidate_list_.get()));
  // TSF may query and advise the button during AddItem.
  if (manager->AddItem(button.get()) != S_OK) {
    button->DetachOwner();
    button->ClearSink();
    return FALSE;
  }
  if (!is_active()) {
    button->DetachOwner();
    manager->RemoveItem(button.get());
    button->ClearSink();
    return FALSE;
  }
  lang_bar_manager_ = std::move(manager);
  lang_bar_button_ = button;
  button->Show(TRUE);
  return TRUE;
}

void tsf_service::uninit_language_bar() {
  auto button = std::move(lang_bar_button_);
  auto manager = std::move(lang_bar_manager_);
  if (!button)
    return;
  button->DetachOwner();
  if (manager)
    manager->RemoveItem(button.get());
  button->ClearSink();
}

void tsf_service::update_language_bar(weasel::ipc_status stat) {
  if (!lang_bar_button_)
    return;
  auto button = lang_bar_button_;
  DWORD flags = 0;
  get_compartment_dword(flags, GUID_COMPARTMENT_KEYBOARD_INPUTMODE_CONVERSION);
  if (stat.ascii_mode)
    flags &= (~TF_CONVERSIONMODE_NATIVE);
  else
    flags |= TF_CONVERSIONMODE_NATIVE;
  if (stat.full_shape)
    flags |= TF_CONVERSIONMODE_FULLSHAPE;
  else
    flags &= (~TF_CONVERSIONMODE_FULLSHAPE);
  set_compartment_dword(flags, GUID_COMPARTMENT_KEYBOARD_INPUTMODE_CONVERSION);

  if (is_active() && lang_bar_button_ == button)
    button->UpdateWeaselStatus(stat);
}

void tsf_service::show_language_bar(BOOL show) {
  if (!lang_bar_button_)
    return;
  lang_bar_button_->Show(show);
}

void tsf_service::enable_language_bar(BOOL enable) {
  if (!lang_bar_button_)
    return;
  lang_bar_button_->SetLangbarStatus(TF_LBI_STATUS_DISABLED, !enable);
}
