module;
#include "../com/globals.h"
#include <ipc/model.h>
#include "../diagnostics/composition_trace.h"
#include <windows.h>
#include <msctf.h>
#include <wil/com.h>
#include <cassert>
#include <oleauto.h>
#include <resource.h>

module weasel.tsf;
import weasel.tsf.ipc_client;
import :service;
import :candidate;
import :language_bar;
import :compartment;

import weasel.tsf.response_parser;

import std;

STDMETHODIMP tsf_compartment_event_sink::QueryInterface(
    REFIID riid,
    _Outptr_ void** ppvObj) {
  if (ppvObj == nullptr)
    return E_INVALIDARG;

  *ppvObj = nullptr;

  if (IsEqualIID(riid, IID_IUnknown) ||
      IsEqualIID(riid, IID_ITfCompartmentEventSink)) {
    *ppvObj = (tsf_compartment_event_sink*)this;
  }

  if (*ppvObj) {
    AddRef();
    return S_OK;
  }

  return E_NOINTERFACE;
}

STDMETHODIMP_(ULONG) tsf_compartment_event_sink::AddRef() {
  return ++_refCount;
}

STDMETHODIMP_(ULONG) tsf_compartment_event_sink::Release() {
  LONG cr = --_refCount;

  assert(_refCount >= 0);

  if (_refCount == 0) {
    delete this;
  }

  return cr;
}

STDMETHODIMP tsf_compartment_event_sink::OnChange(REFGUID guidCompartment) {
  // Keep a local copy in case the callback triggers deactivation, which clears
  // the stored callable and unadvises this object.
  const wil::com_ptr_nothrow<tsf_compartment_event_sink> self(this);
  auto callback = _callback;
  return callback ? callback(guidCompartment) : S_OK;
}

HRESULT tsf_compartment_event_sink::_Advise(wil::com_ptr_nothrow<IUnknown> punk,
                                            REFGUID guidCompartment) {
  wil::com_ptr_nothrow<ITfCompartmentMgr> manager;
  HRESULT hr = punk->QueryInterface(manager.put());
  if (FAILED(hr))
    return hr;
  wil::com_ptr_nothrow<ITfCompartment> compartment;
  hr = manager->GetCompartment(guidCompartment, compartment.put());
  if (FAILED(hr))
    return hr;
  return _subscription.advise(compartment.get(), IID_ITfCompartmentEventSink,
                              static_cast<ITfCompartmentEventSink*>(this));
}

HRESULT tsf_compartment_event_sink::_Unadvise() {
  _callback = {};
  return _subscription.reset();
}

BOOL tsf_service::is_keyboard_disabled() {
  if (!is_active())
    return TRUE;
  wil::com_ptr_nothrow<ITfCompartmentMgr> pCompMgr;
  ITfDocumentMgr* pDocMgrFocus = NULL;
  ITfContext* pContext = NULL;
  BOOL fDisabled = FALSE;

  if ((thread_mgr_->GetFocus(&pDocMgrFocus) != S_OK) ||
      (pDocMgrFocus == NULL)) {
    fDisabled = TRUE;
    goto Exit;
  }

  if ((pDocMgrFocus->GetTop(&pContext) != S_OK) || (pContext == NULL)) {
    fDisabled = TRUE;
    goto Exit;
  }

  if (pContext->QueryInterface(IID_ITfCompartmentMgr, pCompMgr.put_void()) ==
      S_OK) {
    ITfCompartment* pCompartmentDisabled;
    ITfCompartment* pCompartmentEmptyContext;

    /* Check GUID_COMPARTMENT_KEYBOARD_DISABLED */
    if (pCompMgr->GetCompartment(GUID_COMPARTMENT_KEYBOARD_DISABLED,
                                 &pCompartmentDisabled) == S_OK) {
      VARIANT var;
      if (pCompartmentDisabled->GetValue(&var) == S_OK) {
        if (var.vt == VT_I4)  // Even VT_EMPTY, GetValue() can succeed
          fDisabled = (BOOL)var.lVal;
      }
      pCompartmentDisabled->Release();
    }

    /* Check GUID_COMPARTMENT_EMPTYCONTEXT */
    if (pCompMgr->GetCompartment(GUID_COMPARTMENT_EMPTYCONTEXT,
                                 &pCompartmentEmptyContext) == S_OK) {
      VARIANT var;
      if (pCompartmentEmptyContext->GetValue(&var) == S_OK) {
        if (var.vt == VT_I4)  // Even VT_EMPTY, GetValue() can succeed
          fDisabled = (BOOL)var.lVal;
      }
      pCompartmentEmptyContext->Release();
    }
  }

Exit:
  if (pContext)
    pContext->Release();
  if (pDocMgrFocus)
    pDocMgrFocus->Release();
  return fDisabled;
}

BOOL tsf_service::is_keyboard_open() {
  if (!is_active())
    return FALSE;
  wil::com_ptr_nothrow<ITfCompartmentMgr> pCompMgr;
  BOOL fOpen = FALSE;

  if (thread_mgr_->QueryInterface(pCompMgr.put()) == S_OK) {
    wil::com_ptr_nothrow<ITfCompartment> pCompartment;
    if (pCompMgr->GetCompartment(GUID_COMPARTMENT_KEYBOARD_OPENCLOSE,
                                 pCompartment.put()) == S_OK) {
      VARIANT var;
      if (pCompartment->GetValue(&var) == S_OK) {
        if (var.vt == VT_I4)  // Even VT_EMPTY, GetValue() can succeed
          fOpen = (BOOL)var.lVal;
      }
    }
  }
  return fOpen;
}

HRESULT tsf_service::set_keyboard_open(BOOL fOpen) {
  if (!is_active())
    return E_FAIL;
  HRESULT hr = E_FAIL;
  wil::com_ptr_nothrow<ITfCompartmentMgr> pCompMgr;

  if (thread_mgr_->QueryInterface(pCompMgr.put()) == S_OK) {
    wil::com_ptr_nothrow<ITfCompartment> pCompartment;
    if (pCompMgr->GetCompartment(GUID_COMPARTMENT_KEYBOARD_OPENCLOSE,
                                 pCompartment.put()) == S_OK) {
      VARIANT var;
      var.vt = VT_I4;
      var.lVal = fOpen;
      hr = pCompartment->SetValue(client_id_, &var);
    }
  }

  return hr;
}

HRESULT tsf_service::get_compartment_dword(DWORD& value, const GUID guid) {
  if (!is_active())
    return E_FAIL;
  HRESULT hr = E_FAIL;
  wil::com_ptr_nothrow<ITfCompartmentMgr> pComMgr;
  if (thread_mgr_->QueryInterface(pComMgr.put()) == S_OK) {
    wil::com_ptr_nothrow<ITfCompartment> pCompartment;
    if (pComMgr->GetCompartment(guid, pCompartment.put()) == S_OK) {
      VARIANT var;
      if (pCompartment->GetValue(&var) == S_OK) {
        if (var.vt == VT_I4)
          value = var.lVal;
        else
          hr = S_FALSE;
      }
    }
  }
  return hr;
}

HRESULT tsf_service::set_compartment_dword(const DWORD& value,
                                           const GUID guid) {
  if (!is_active())
    return E_FAIL;
  HRESULT hr = S_OK;
  wil::com_ptr_nothrow<ITfCompartmentMgr> pComMgr;
  if (thread_mgr_->QueryInterface(pComMgr.put()) == S_OK) {
    wil::com_ptr_nothrow<ITfCompartment> pCompartment;
    if (pComMgr->GetCompartment(guid, pCompartment.put()) == S_OK) {
      VARIANT var;
      var.vt = VT_I4;
      var.lVal = value;
      hr = pCompartment->SetValue(client_id_, &var);
    }
  }
  return hr;
}

BOOL tsf_service::init_compartment() {
  auto callback = [this](REFGUID guid) -> HRESULT {
    if (!is_active())
      return S_OK;
    const wil::com_ptr_nothrow<tsf_service> owner(this);
    return owner->handle_compartment(guid);
  };
  wil::com_ptr_nothrow<tsf_compartment_event_sink> keyboard;
  keyboard.attach(new tsf_compartment_event_sink(callback));
  keyboard_compartment_sink_ = keyboard;
  if (FAILED(keyboard->_Advise(thread_mgr_.get(),
                               GUID_COMPARTMENT_KEYBOARD_OPENCLOSE)) ||
      !is_active())
    return FALSE;

  wil::com_ptr_nothrow<tsf_compartment_event_sink> conversion;
  conversion.attach(new tsf_compartment_event_sink(callback));
  conversion_compartment_sink_ = conversion;
  return SUCCEEDED(conversion->_Advise(
             thread_mgr_.get(),
             GUID_COMPARTMENT_KEYBOARD_INPUTMODE_CONVERSION)) &&
         is_active();
}

void tsf_service::uninit_compartment() {
  auto keyboard = std::move(keyboard_compartment_sink_);
  auto conversion = std::move(conversion_compartment_sink_);
  if (keyboard)
    keyboard->_Unadvise();
  if (conversion)
    conversion->_Unadvise();
}

HRESULT tsf_service::handle_compartment(REFGUID guidCompartment) {
  if (!is_active())
    return S_OK;
  if (IsEqualGUID(guidCompartment, GUID_COMPARTMENT_KEYBOARD_OPENCLOSE)) {
    if (keyboard_open_close_enabled_) {
      BOOL isOpen = is_keyboard_open();
      // clear composition when close keyboard
      if (!isOpen && edit_session_context_) {
        client_.clear_composition();
        end_composition(edit_session_context_, true);
      }
      enable_language_bar(isOpen);
      update_language_bar(status_);
    } else {
      status_.ascii_mode = !status_.ascii_mode;
      set_keyboard_open(true);
      if (lang_bar_button_ && lang_bar_button_->IsLangBarDisabled())
        enable_language_bar(true);
      handle_lang_bar_menu_select(status_.ascii_mode
                                      ? ID_WEASELTRAY_ENABLE_ASCII
                                      : ID_WEASELTRAY_DISABLE_ASCII);
      if (edit_session_context_)
        client_.clear_composition();
      update_language_bar(status_);
    }
  } else if (IsEqualGUID(guidCompartment,
                         GUID_COMPARTMENT_KEYBOARD_INPUTMODE_CONVERSION)) {
    BOOL isOpen = is_keyboard_open();
    if (isOpen) {
      weasel::response_parser parser(nullptr, nullptr, &status_, nullptr,
                                     &candidate_list_->style());
      bool ok = client_.get_response_data(std::ref(parser));
      update_language_bar(status_);
    }
  }
  return S_OK;
}
