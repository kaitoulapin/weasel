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

namespace {
constexpr DWORD lang_bar_item_sink_cookie = 0x42424242;

void copy_native_menu(HMENU native_menu, ITfMenu* tf_menu) {
  // Copy the subset of the native tray menu supported by ITfMenu.
  const int item_count = GetMenuItemCount(native_menu);
  for (int i = 0; i < item_count; ++i) {
    MENUITEMINFOW info{};
    info.cbSize = sizeof(info);
    info.fMask = MIIM_FTYPE | MIIM_ID | MIIM_STRING;
    if (!GetMenuItemInfoW(native_menu, i, TRUE, &info))
      continue;
    const auto id = info.wID;
    if (info.fType == MFT_SEPARATOR) {
      tf_menu->AddMenuItem(id, TF_LBMENUF_SEPARATOR, nullptr, nullptr, nullptr,
                           0, nullptr);
    } else if (info.fType == MFT_STRING) {
      std::wstring text(static_cast<size_t>(info.cch) + 1, L'\0');
      info.dwTypeData = text.data();
      info.cch = static_cast<UINT>(text.size());
      if (GetMenuItemInfoW(native_menu, i, TRUE, &info))
        tf_menu->AddMenuItem(id, 0, nullptr, nullptr, text.data(), info.cch,
                             nullptr);
    }
  }
}

LPCWSTR weasel_registry_name() {
  return weasel::is_wow64() ? L"Software\\WOW6432Node\\Rime\\Weasel"
                            : L"Software\\Rime\\Weasel";
}

wil::unique_hmenu load_language_bar_menu() {
  wil::unique_hmenu menu(
      LoadMenuW(module_instance(), MAKEINTRESOURCE(IDR_MENU_POPUP)));
  if (!menu)
    return {};
  std::wstring dir;
  weasel::read_registry_string(HKEY_LOCAL_MACHINE, weasel_registry_name(),
                               L"WeaselRoot", dir);
  weasel::localize_native_menu(GetSubMenu(menu.get(), 0),
                               weasel::native_ui_language(), true);
  weasel::prune_config_menu(GetSubMenu(menu.get(), 0), dir);
  return menu;
}

bool open(const std::wstring& path) {
  // ShellExecute returns a pseudo-handle; values <= 32 are error codes.
  constexpr std::uintptr_t maximum_shell_error = 32;
  // ShellExecute documents an integer pseudo-handle, not an HINSTANCE.
  // NOLINTNEXTLINE(cppcoreguidelines-pro-type-reinterpret-cast)
  return reinterpret_cast<std::uintptr_t>(ShellExecuteW(
             nullptr, L"open", path.c_str(), nullptr, nullptr, SW_SHOWNORMAL)) >
         maximum_shell_error;
}
}  // namespace

tsf_lang_bar_item_button::tsf_lang_bar_item_button(
    tsf_service* text_service,
    REFGUID guid,
    tsf_candidate_list* candidate)
    : guid_(guid),
      owner_(text_service),
      candidate_(candidate),
      localized_label_(
          weasel::native_text(weasel::native_ui_language(),
                              weasel::native_message::lang_bar_label)),
      localized_tooltip_(
          weasel::native_text(weasel::native_ui_language(),
                              weasel::native_message::lang_bar_tooltip)),
      style_(candidate->style()) {}

tsf_lang_bar_item_button::~tsf_lang_bar_item_button() = default;

STDMETHODIMP tsf_lang_bar_item_button::QueryInterface(REFIID riid,
                                                      void** ppv_object) {
  if (ppv_object == nullptr)
    return E_INVALIDARG;

  *ppv_object = nullptr;
  if (IsEqualIID(riid, IID_IUnknown) || IsEqualIID(riid, IID_ITfLangBarItem) ||
      IsEqualIID(riid, IID_ITfLangBarItemButton))
    *ppv_object = static_cast<ITfLangBarItemButton*>(this);
  else if (IsEqualIID(riid, IID_ITfSource))
    *ppv_object = static_cast<ITfSource*>(this);

  if (*ppv_object) {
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

STDMETHODIMP tsf_lang_bar_item_button::GetInfo(TF_LANGBARITEMINFO* info) {
  info->clsidService = text_service_clsid;
  info->guidItem = guid_;
  info->dwStyle = TF_LBI_STYLE_BTN_BUTTON | TF_LBI_STYLE_BTN_MENU |
                  TF_LBI_STYLE_SHOWNINTRAY;
  info->ulSort = 1;
  wcsncpy_s(std::data(info->szDescription), std::size(info->szDescription),
            localized_label_, _TRUNCATE);
  return S_OK;
}

STDMETHODIMP tsf_lang_bar_item_button::GetStatus(DWORD* status) {
  *status = status_;
  return S_OK;
}

STDMETHODIMP tsf_lang_bar_item_button::Show(BOOL show) {
  set_lang_bar_status(TF_LBI_STATUS_HIDDEN, show ? FALSE : TRUE);
  return S_OK;
}

STDMETHODIMP tsf_lang_bar_item_button::GetTooltipString(BSTR* tooltip) {
  *tooltip = SysAllocString(localized_tooltip_);

  return (*tooltip == nullptr) ? E_OUTOFMEMORY : S_OK;
}

STDMETHODIMP tsf_lang_bar_item_button::OnClick(TfLBIClick click,
                                               POINT pt,
                                               const RECT* area) {
  if (!owner_ || !owner_->is_active())
    return S_OK;
  const wil::com_ptr_nothrow<tsf_service> owner(owner_);
  if (click == TF_LBI_CLK_LEFT) {
    owner->handle_lang_bar_menu_select(
        ascii_mode_ ? ID_WEASELTRAY_DISABLE_ASCII : ID_WEASELTRAY_ENABLE_ASCII);
    ascii_mode_ = !ascii_mode_;
    if (auto sink = sink_) {
      sink->OnUpdate(TF_LBI_STATUS | TF_LBI_ICON);
    }
  } else if (click == TF_LBI_CLK_RIGHT) {
    /* Open menu */
    HWND hwnd = owner->get_focused_context_window();
    if (hwnd != nullptr) {
      auto menu = load_language_bar_menu();
      if (!menu)
        return E_FAIL;
      HMENU popup_menu = GetSubMenu(menu.get(), 0);
      UINT command_id = TrackPopupMenuEx(
          popup_menu, TPM_NONOTIFY | TPM_RETURNCMD | TPM_HORPOSANIMATION, pt.x,
          pt.y, hwnd, nullptr);
      menu.reset();
      if (owner_ && owner->is_active())
        owner->handle_lang_bar_menu_select(command_id);
    }
  }
  return S_OK;
}

STDMETHODIMP tsf_lang_bar_item_button::InitMenu(ITfMenu* menu) {
  if (!menu)
    return E_INVALIDARG;
  try {
    auto native_menu = load_language_bar_menu();
    if (!native_menu)
      return E_FAIL;
    copy_native_menu(GetSubMenu(native_menu.get(), 0), menu);
    return S_OK;
  } catch (const std::bad_alloc&) {
    return E_OUTOFMEMORY;
  } catch (...) {
    return E_FAIL;
  }
}

STDMETHODIMP tsf_lang_bar_item_button::OnMenuSelect(UINT command_id) {
  if (owner_ && owner_->is_active()) {
    const wil::com_ptr_nothrow<tsf_service> owner(owner_);
    owner->handle_lang_bar_menu_select(command_id);
  }
  return S_OK;
}

STDMETHODIMP tsf_lang_bar_item_button::GetIcon(HICON* icon) {
  if (ascii_mode_) {
    if (style_.current_ascii_icon.empty())
      *icon = static_cast<HICON>(
          LoadImageW(module_instance(), MAKEINTRESOURCEW(IDI_EN), IMAGE_ICON,
                     GetSystemMetrics(SM_CXSMICON),
                     GetSystemMetrics(SM_CYSMICON), LR_SHARED));
    else
      *icon = static_cast<HICON>(
          LoadImageW(nullptr, style_.current_ascii_icon.c_str(), IMAGE_ICON,
                     GetSystemMetrics(SM_CXSMICON),
                     GetSystemMetrics(SM_CYSMICON), LR_LOADFROMFILE));
  } else {
    if (style_.current_zhung_icon.empty())
      *icon = static_cast<HICON>(
          LoadImageW(module_instance(), MAKEINTRESOURCEW(IDI_ZH), IMAGE_ICON,
                     GetSystemMetrics(SM_CXSMICON),
                     GetSystemMetrics(SM_CYSMICON), LR_SHARED));
    else
      *icon = static_cast<HICON>(
          LoadImageW(nullptr, style_.current_zhung_icon.c_str(), IMAGE_ICON,
                     GetSystemMetrics(SM_CXSMICON),
                     GetSystemMetrics(SM_CYSMICON), LR_LOADFROMFILE));
  }
  return (*icon == nullptr) ? E_FAIL : S_OK;
}

STDMETHODIMP tsf_lang_bar_item_button::GetText(BSTR* text) {
  *text = SysAllocString(localized_label_);
  return (*text == nullptr) ? E_OUTOFMEMORY : S_OK;
}

STDMETHODIMP tsf_lang_bar_item_button::AdviseSink(REFIID riid,
                                                  IUnknown* punk,
                                                  DWORD* cookie) {
  if (!owner_)
    return CONNECT_E_NOCONNECTION;
  if (!IsEqualIID(riid, IID_ITfLangBarItemSink))
    return CONNECT_E_CANNOTCONNECT;
  if (sink_ != nullptr)
    return CONNECT_E_ADVISELIMIT;

  if (punk->QueryInterface(IID_ITfLangBarItemSink, sink_.put_void()) != S_OK) {
    sink_ = nullptr;
    return E_NOINTERFACE;
  }
  *cookie = lang_bar_item_sink_cookie;
  return S_OK;
}

STDMETHODIMP tsf_lang_bar_item_button::UnadviseSink(DWORD cookie) {
  if (cookie != lang_bar_item_sink_cookie || sink_ == nullptr)
    return CONNECT_E_NOCONNECTION;
  sink_ = nullptr;
  return S_OK;
}

void tsf_lang_bar_item_button::update_weasel_status(
    const weasel::ipc_status& stat) {
  if (stat.ascii_mode != ascii_mode_) {
    ascii_mode_ = stat.ascii_mode;
  }
  if (current_schema_zhung_icon_ != style_.current_zhung_icon) {
    current_schema_zhung_icon_ = style_.current_zhung_icon;
  }
  if (current_schema_ascii_icon_ != style_.current_ascii_icon) {
    current_schema_ascii_icon_ = style_.current_ascii_icon;
  }
  if (auto sink = sink_) {
    sink->OnUpdate(TF_LBI_STATUS | TF_LBI_ICON);
  }
}

void tsf_lang_bar_item_button::set_lang_bar_status(DWORD flags, BOOL set) {
  BOOL changed = FALSE;

  if (set) {
    if (!(status_ & flags)) {
      status_ |= flags;
      changed = TRUE;
    }
  } else {
    if (status_ & flags) {
      status_ &= ~flags;
      changed = TRUE;
    }
  }

  if (auto sink = sink_; changed && sink) {
    sink->OnUpdate(TF_LBI_STATUS | TF_LBI_ICON);
  }

  return;
}

std::wstring tsf_service::get_root_dir() {
  std::wstring dir{};
  weasel::read_registry_string(HKEY_LOCAL_MACHINE, weasel_registry_name(),
                               L"WeaselRoot", dir);
  return dir;
}

void tsf_service::handle_lang_bar_menu_select(UINT command_id) {
  if (!is_active())
    return;
  std::wstring dir{};
  switch (command_id) {
    case ID_WEASELTRAY_RERUN_SERVICE:
    case ID_WEASELTRAY_INSTALLDIR:
      if (weasel::read_registry_string(HKEY_LOCAL_MACHINE,
                                       weasel_registry_name(), L"WeaselRoot",
                                       dir) == ERROR_SUCCESS) {
        if (command_id == ID_WEASELTRAY_RERUN_SERVICE) {
          weasel::launch_local_program(dir, L"WeaselServer.exe");
        } else
          open(dir);
      }
      break;
    case ID_WEASELTRAY_USERCONFIG:
      dir = weasel::user_data_path().wstring();
      if (!dir.empty() && std::filesystem::exists(dir))
        open(dir);
      else
        MessageBoxW(nullptr,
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
      client_.tray_command(command_id);
      break;
  }
}

HWND tsf_service::get_focused_context_window() {
  if (!is_active())
    return nullptr;
  HWND hwnd = nullptr;
  wil::com_ptr_nothrow<ITfDocumentMgr> document;
  if (thread_mgr_->GetFocus(document.put()) == S_OK && document) {
    wil::com_ptr_nothrow<ITfContext> context;
    if (document->GetTop(context.put()) == S_OK && context) {
      wil::com_ptr_nothrow<ITfContextView> view;
      if (context->GetActiveView(view.put()) == S_OK && view)
        view->GetWnd(&hwnd);
    }
  }

  if (hwnd == nullptr) {
    HWND foreground = GetForegroundWindow();
    if (GetWindowThreadProcessId(foreground, nullptr) == GetCurrentThreadId())
      hwnd = foreground;
  }

  return hwnd;
}

BOOL tsf_service::init_language_bar() {
  wil::com_ptr_nothrow<ITfLangBarItemMgr> manager;
  if (thread_mgr_->QueryInterface(manager.put()) != S_OK)
    return FALSE;
  wil::com_ptr_nothrow<tsf_lang_bar_item_button> button;
  // Adopt the COM object's initial reference.
  // NOLINTNEXTLINE(cppcoreguidelines-owning-memory)
  button.attach(new tsf_lang_bar_item_button(this, input_mode_guid,
                                             candidate_list_.get()));
  // TSF may query and advise the button during AddItem.
  if (manager->AddItem(button.get()) != S_OK) {
    button->detach_owner();
    button->clear_sink();
    return FALSE;
  }
  if (!is_active()) {
    button->detach_owner();
    manager->RemoveItem(button.get());
    button->clear_sink();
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
  button->detach_owner();
  if (manager)
    manager->RemoveItem(button.get());
  button->clear_sink();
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
    button->update_weasel_status(stat);
}

void tsf_service::show_language_bar(BOOL show) {
  if (!lang_bar_button_)
    return;
  lang_bar_button_->Show(show);
}

void tsf_service::enable_language_bar(BOOL enable) {
  if (!lang_bar_button_)
    return;
  lang_bar_button_->set_lang_bar_status(TF_LBI_STATUS_DISABLED, !enable);
}
