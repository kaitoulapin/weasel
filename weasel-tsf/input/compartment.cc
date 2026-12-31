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

STDMETHODIMP CCompartmentEventSink::QueryInterface(REFIID riid,
                                                   _Outptr_ void** ppvObj) {
  if (ppvObj == nullptr)
    return E_INVALIDARG;

  *ppvObj = nullptr;

  if (IsEqualIID(riid, IID_IUnknown) ||
      IsEqualIID(riid, IID_ITfCompartmentEventSink)) {
    *ppvObj = (CCompartmentEventSink*)this;
  }

  if (*ppvObj) {
    AddRef();
    return S_OK;
  }

  return E_NOINTERFACE;
}

STDMETHODIMP_(ULONG) CCompartmentEventSink::AddRef() {
  return ++_refCount;
}

STDMETHODIMP_(ULONG) CCompartmentEventSink::Release() {
  LONG cr = --_refCount;

  assert(_refCount >= 0);

  if (_refCount == 0) {
    delete this;
  }

  return cr;
}

STDMETHODIMP CCompartmentEventSink::OnChange(REFGUID guidCompartment) {
  // Keep a local copy in case the callback triggers deactivation, which clears
  // the stored callable and unadvises this object.
  const wil::com_ptr_nothrow<CCompartmentEventSink> self(this);
  auto callback = _callback;
  return callback ? callback(guidCompartment) : S_OK;
}

HRESULT CCompartmentEventSink::_Advise(wil::com_ptr_nothrow<IUnknown> punk,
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

HRESULT CCompartmentEventSink::_Unadvise() {
  _callback = {};
  return _subscription.reset();
}

BOOL WeaselTSF::_IsKeyboardDisabled() {
  if (!IsActive())
    return TRUE;
  wil::com_ptr_nothrow<ITfCompartmentMgr> pCompMgr;
  ITfDocumentMgr* pDocMgrFocus = NULL;
  ITfContext* pContext = NULL;
  BOOL fDisabled = FALSE;

  if ((_pThreadMgr->GetFocus(&pDocMgrFocus) != S_OK) ||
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

BOOL WeaselTSF::_IsKeyboardOpen() {
  if (!IsActive())
    return FALSE;
  wil::com_ptr_nothrow<ITfCompartmentMgr> pCompMgr;
  BOOL fOpen = FALSE;

  if (_pThreadMgr->QueryInterface(pCompMgr.put()) == S_OK) {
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

HRESULT WeaselTSF::_SetKeyboardOpen(BOOL fOpen) {
  if (!IsActive())
    return E_FAIL;
  HRESULT hr = E_FAIL;
  wil::com_ptr_nothrow<ITfCompartmentMgr> pCompMgr;

  if (_pThreadMgr->QueryInterface(pCompMgr.put()) == S_OK) {
    wil::com_ptr_nothrow<ITfCompartment> pCompartment;
    if (pCompMgr->GetCompartment(GUID_COMPARTMENT_KEYBOARD_OPENCLOSE,
                                 pCompartment.put()) == S_OK) {
      VARIANT var;
      var.vt = VT_I4;
      var.lVal = fOpen;
      hr = pCompartment->SetValue(_tfClientId, &var);
    }
  }

  return hr;
}

HRESULT WeaselTSF::_GetCompartmentDWORD(DWORD& value, const GUID guid) {
  if (!IsActive())
    return E_FAIL;
  HRESULT hr = E_FAIL;
  wil::com_ptr_nothrow<ITfCompartmentMgr> pComMgr;
  if (_pThreadMgr->QueryInterface(pComMgr.put()) == S_OK) {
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

HRESULT WeaselTSF::_SetCompartmentDWORD(const DWORD& value, const GUID guid) {
  if (!IsActive())
    return E_FAIL;
  HRESULT hr = S_OK;
  wil::com_ptr_nothrow<ITfCompartmentMgr> pComMgr;
  if (_pThreadMgr->QueryInterface(pComMgr.put()) == S_OK) {
    wil::com_ptr_nothrow<ITfCompartment> pCompartment;
    if (pComMgr->GetCompartment(guid, pCompartment.put()) == S_OK) {
      VARIANT var;
      var.vt = VT_I4;
      var.lVal = value;
      hr = pCompartment->SetValue(_tfClientId, &var);
    }
  }
  return hr;
}

BOOL WeaselTSF::_InitCompartment() {
  auto callback = [this](REFGUID guid) -> HRESULT {
    if (!IsActive())
      return S_OK;
    const wil::com_ptr_nothrow<WeaselTSF> owner(this);
    return owner->_HandleCompartment(guid);
  };
  wil::com_ptr_nothrow<CCompartmentEventSink> keyboard;
  keyboard.attach(new CCompartmentEventSink(callback));
  _pKeyboardCompartmentSink = keyboard;
  if (FAILED(keyboard->_Advise(_pThreadMgr.get(),
                               GUID_COMPARTMENT_KEYBOARD_OPENCLOSE)) ||
      !IsActive())
    return FALSE;

  wil::com_ptr_nothrow<CCompartmentEventSink> conversion;
  conversion.attach(new CCompartmentEventSink(callback));
  _pConvertionCompartmentSink = conversion;
  return SUCCEEDED(conversion->_Advise(
             _pThreadMgr.get(),
             GUID_COMPARTMENT_KEYBOARD_INPUTMODE_CONVERSION)) &&
         IsActive();
}

void WeaselTSF::_UninitCompartment() {
  auto keyboard = std::move(_pKeyboardCompartmentSink);
  auto conversion = std::move(_pConvertionCompartmentSink);
  if (keyboard)
    keyboard->_Unadvise();
  if (conversion)
    conversion->_Unadvise();
}

HRESULT WeaselTSF::_HandleCompartment(REFGUID guidCompartment) {
  if (!IsActive())
    return S_OK;
  if (IsEqualGUID(guidCompartment, GUID_COMPARTMENT_KEYBOARD_OPENCLOSE)) {
    if (_isToOpenClose) {
      BOOL isOpen = _IsKeyboardOpen();
      // clear composition when close keyboard
      if (!isOpen && _pEditSessionContext) {
        client_.clear_composition();
        _EndComposition(_pEditSessionContext, true);
      }
      _EnableLanguageBar(isOpen);
      _UpdateLanguageBar(_status);
    } else {
      _status.ascii_mode = !_status.ascii_mode;
      _SetKeyboardOpen(true);
      if (_pLangBarButton && _pLangBarButton->IsLangBarDisabled())
        _EnableLanguageBar(true);
      _HandleLangBarMenuSelect(_status.ascii_mode
                                   ? ID_WEASELTRAY_ENABLE_ASCII
                                   : ID_WEASELTRAY_DISABLE_ASCII);
      if (_pEditSessionContext)
        client_.clear_composition();
      _UpdateLanguageBar(_status);
    }
  } else if (IsEqualGUID(guidCompartment,
                         GUID_COMPARTMENT_KEYBOARD_INPUTMODE_CONVERSION)) {
    BOOL isOpen = _IsKeyboardOpen();
    if (isOpen) {
      weasel::response_parser parser(nullptr, nullptr, &_status, nullptr,
                                     &_cand->style());
      bool ok = client_.get_response_data(std::ref(parser));
      _UpdateLanguageBar(_status);
    }
  }
  return S_OK;
}
