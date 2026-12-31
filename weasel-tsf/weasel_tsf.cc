module;
#include "com/globals.h"
#include <windows.h>
#include <msctf.h>
#include <wil/com.h>
#include <cassert>
#include <ipc/model.h>
#include <ipc/key_event.h>
#include <wil/resource.h>
#include "diagnostics/composition_trace.h"

module weasel.tsf;
import weasel.tsf.ipc_client;
import :service;
import :candidate;
import :language_bar;
import :compartment;

import weasel.tsf.response_parser;

import std;
import weasel.process;
import weasel.log;
import weasel.system;

#ifdef WEASEL_TSF_DIAGNOSTICS
tsf_service::tsf_service() {
  initialize_composition_trace();
}
#else
tsf_service::tsf_service() = default;
#endif
tsf_service::~tsf_service() {
  // Active sinks or outstanding edit sessions own references to this service.
  // A never-activated or fully deactivated service has no live owner callbacks.
  if (candidate_list_)
    candidate_list_->detach_owner();
}

STDMETHODIMP tsf_service::QueryInterface(REFIID riid, void** ppv_object) {
  if (ppv_object == nullptr)
    return E_INVALIDARG;

  *ppv_object = nullptr;

  if (IsEqualIID(riid, IID_IUnknown) ||
      IsEqualIID(riid, IID_ITfTextInputProcessor))
    *ppv_object = static_cast<ITfTextInputProcessor*>(this);
  else if (IsEqualIID(riid, IID_ITfTextInputProcessorEx))
    *ppv_object = static_cast<ITfTextInputProcessorEx*>(this);
  else if (IsEqualIID(riid, IID_ITfThreadMgrEventSink))
    *ppv_object = static_cast<ITfThreadMgrEventSink*>(this);
  else if (IsEqualIID(riid, IID_ITfTextEditSink))
    *ppv_object = static_cast<ITfTextEditSink*>(this);
  else if (IsEqualIID(riid, IID_ITfTextLayoutSink))
    *ppv_object = static_cast<ITfTextLayoutSink*>(this);
  else if (IsEqualIID(riid, IID_ITfKeyEventSink))
    *ppv_object = static_cast<ITfKeyEventSink*>(this);
  else if (IsEqualIID(riid, IID_ITfCompositionSink))
    *ppv_object = static_cast<ITfCompositionSink*>(this);
  else if (IsEqualIID(riid, IID_ITfEditSession))
    *ppv_object = static_cast<ITfEditSession*>(this);
  else if (IsEqualIID(riid, IID_ITfThreadFocusSink))
    *ppv_object = static_cast<ITfThreadFocusSink*>(this);
  else if (IsEqualIID(riid, IID_ITfDisplayAttributeProvider))
    *ppv_object = static_cast<ITfDisplayAttributeProvider*>(this);

  if (*ppv_object) {
    AddRef();
    return S_OK;
  }
  return E_NOINTERFACE;
}

STDMETHODIMP_(ULONG) tsf_service::AddRef() {
  return ++ref_count_;
}

STDMETHODIMP_(ULONG) tsf_service::Release() {
  LONG cr = --ref_count_;

  assert(ref_count_ >= 0);

  if (ref_count_ == 0)
    delete this;

  return cr;
}

STDMETHODIMP tsf_service::Activate(ITfThreadMgr* thread_manager,
                                   TfClientId client_id) {
  return ActivateEx(thread_manager, client_id, 0U);
}

STDMETHODIMP tsf_service::Deactivate() {
  if (!thread_mgr_ || deactivating_)
    return S_OK;
  // Unadvise can release the last TSF-held reference or re-enter a callback.
  const wil::com_ptr_nothrow<tsf_service> keep_alive(this);
  TSF_TRACE("Deactivate", TSF_OBJECT(this),
            TraceLoggingUInt64(activation_generation(), "activation"));
  deactivating_ = true;
  uninit_thread_focus_sink();
  uninit_thread_mgr_event_sink();
  uninit_key_event_sink();
  init_text_edit_sink(nullptr);
  uninit_compartment();
  uninit_language_bar();

  if (active_composition_.current() && edit_session_context_)
    end_composition(edit_session_context_, TRUE);
  finalize_composition();
  if (candidate_list_) {
    candidate_list_->detach_owner();
    candidate_list_.reset();
  }
  client_.disconnect();
  edit_session_context_.reset();
  reset_pending_ui(true);
  key_dispatch_.reset();
  cuas_workaround_tested_ = cuas_workaround_enabled_ = FALSE;
  async_edit_ = committed_ = keyboard_open_close_enabled_ = FALSE;
  status_ = {};
  pending_candidate_.clear_status();
  reconnect_state_.reset();
  thread_mgr_.reset();
  client_id_ = TF_CLIENTID_NULL;
  deactivating_ = false;
  return S_OK;
}

STDMETHODIMP tsf_service::ActivateEx(ITfThreadMgr* thread_manager,
                                     TfClientId client_id,
                                     DWORD /*dwFlags*/) {
  if (!thread_manager || thread_mgr_ || deactivating_)
    return E_INVALIDARG;
  const auto fail = [this](HRESULT hr) {
    Deactivate();
    return hr;
  };
  try {
    // Adopt the COM object's initial reference.
    // NOLINTNEXTLINE(cppcoreguidelines-owning-memory)
    candidate_list_.attach(new tsf_candidate_list(this));
    ++activation_generation_;
    TSF_TRACE("Activate", TSF_OBJECT(this),
              TraceLoggingUInt64(activation_generation(), "activation"));
    weasel::load_log_level();
    thread_mgr_ = thread_manager;
    client_id_ = client_id;
    wil::com_ptr_nothrow<ITfDocumentMgr> focus;

    if (!init_thread_mgr_event_sink() || !is_active())
      return fail(E_FAIL);
    if (thread_mgr_->GetFocus(focus.put()) == S_OK && focus)
      init_text_edit_sink(focus);
    if (!is_active() || !init_key_event_sink() || !is_active())
      return fail(E_FAIL);
    // Some applications do not provide display attribute information.
    init_display_attribute_guid_atom();
    if (!is_active() || !init_language_bar() || !is_active())
      return fail(E_FAIL);
    if (!is_keyboard_open())
      set_keyboard_open(TRUE);
    if (!is_active() || !init_compartment() || !is_active() ||
        !init_thread_focus_sink() || !is_active())
      return fail(E_FAIL);
    ensure_server_connected();
    return S_OK;
  } catch (const std::bad_alloc&) {
    return fail(E_OUTOFMEMORY);
  } catch (...) {
    return fail(E_FAIL);
  }
}

STDMETHODIMP tsf_service::OnSetThreadFocus() {
  TSF_TRACE("ThreadFocusIn", TSF_OBJECT(this),
            TraceLoggingUInt64(focus_generation(), "focus"));
  if (!is_active())
    return S_OK;
  std::wstring toggle_ime_on_open_close{};
  weasel::read_registry_string(HKEY_CURRENT_USER, L"Software\\Rime\\weasel",
                               L"ToggleImeOnOpenClose",
                               toggle_ime_on_open_close);
  keyboard_open_close_enabled_ = (toggle_ime_on_open_close == L"yes");
  if (ensure_server_connected() && is_active()) {
    client_.process_key_event(weasel::key_event{});
    weasel::response_parser parser(nullptr, nullptr, &status_, nullptr,
                                   &candidate_list_->style());
    bool ok = client_.get_response_data(std::ref(parser));
    if (ok)
      update_language_bar(status_);
  }
  return S_OK;
}
STDMETHODIMP tsf_service::OnKillThreadFocus() {
  TSF_TRACE("ThreadFocusOut", TSF_OBJECT(this),
            TraceLoggingUInt64(focus_generation(), "focus"));
  if (is_active())
    abort_composition();
  return S_OK;
}
BOOL tsf_service::init_thread_focus_sink() {
  return SUCCEEDED(
      thread_focus_sink_.advise(thread_mgr_.get(), IID_ITfThreadFocusSink,
                                static_cast<ITfThreadFocusSink*>(this)));
}

void tsf_service::uninit_thread_focus_sink() {
  thread_focus_sink_.reset();
}

STDMETHODIMP tsf_service::OnActivated(REFCLSID clsid,
                                      REFGUID guid_profile,
                                      BOOL is_activated) {
  if (!is_active() || !IsEqualCLSID(clsid, text_service_clsid)) {
    return S_OK;
  }

  if (is_activated) {
    show_language_bar(TRUE);
    update_language_bar(status_);
  } else {
    delete_candidate_list();
    show_language_bar(FALSE);
  }
  return S_OK;
}
