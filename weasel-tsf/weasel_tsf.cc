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
WeaselTSF::WeaselTSF() {
  initialize_composition_trace();
}
#else
WeaselTSF::WeaselTSF() = default;
#endif
WeaselTSF::~WeaselTSF() {
  // Active sinks or outstanding edit sessions own references to this service.
  // A never-activated or fully deactivated service has no live owner callbacks.
  if (_cand)
    _cand->DetachOwner();
}

STDMETHODIMP WeaselTSF::QueryInterface(REFIID riid, void** ppvObject) {
  if (ppvObject == NULL)
    return E_INVALIDARG;

  *ppvObject = NULL;

  if (IsEqualIID(riid, IID_IUnknown) ||
      IsEqualIID(riid, IID_ITfTextInputProcessor))
    *ppvObject = (ITfTextInputProcessor*)this;
  else if (IsEqualIID(riid, IID_ITfTextInputProcessorEx))
    *ppvObject = (ITfTextInputProcessorEx*)this;
  else if (IsEqualIID(riid, IID_ITfThreadMgrEventSink))
    *ppvObject = (ITfThreadMgrEventSink*)this;
  else if (IsEqualIID(riid, IID_ITfTextEditSink))
    *ppvObject = (ITfTextEditSink*)this;
  else if (IsEqualIID(riid, IID_ITfTextLayoutSink))
    *ppvObject = (ITfTextLayoutSink*)this;
  else if (IsEqualIID(riid, IID_ITfKeyEventSink))
    *ppvObject = (ITfKeyEventSink*)this;
  else if (IsEqualIID(riid, IID_ITfCompositionSink))
    *ppvObject = (ITfCompositionSink*)this;
  else if (IsEqualIID(riid, IID_ITfEditSession))
    *ppvObject = (ITfEditSession*)this;
  else if (IsEqualIID(riid, IID_ITfThreadFocusSink))
    *ppvObject = (ITfThreadFocusSink*)this;
  else if (IsEqualIID(riid, IID_ITfDisplayAttributeProvider))
    *ppvObject = (ITfDisplayAttributeProvider*)this;

  if (*ppvObject) {
    AddRef();
    return S_OK;
  }
  return E_NOINTERFACE;
}

STDMETHODIMP_(ULONG) WeaselTSF::AddRef() {
  return ++_cRef;
}

STDMETHODIMP_(ULONG) WeaselTSF::Release() {
  LONG cr = --_cRef;

  assert(_cRef >= 0);

  if (_cRef == 0)
    delete this;

  return cr;
}

STDMETHODIMP WeaselTSF::Activate(ITfThreadMgr* pThreadMgr,
                                 TfClientId tfClientId) {
  return ActivateEx(pThreadMgr, tfClientId, 0U);
}

STDMETHODIMP WeaselTSF::Deactivate() {
  if (!_pThreadMgr || _deactivating)
    return S_OK;
  // Unadvise can release the last TSF-held reference or re-enter a callback.
  const wil::com_ptr_nothrow<WeaselTSF> keepAlive(this);
  TSF_TRACE("Deactivate", TSF_OBJECT(this),
            TraceLoggingUInt64(ActivationGeneration(), "activation"));
  _deactivating = true;
  _UninitThreadFocusSink();
  _UninitThreadMgrEventSink();
  _UninitKeyEventSink();
  _InitTextEditSink(nullptr);
  _UninitCompartment();
  _UninitLanguageBar();

  if (active_composition_.current() && _pEditSessionContext)
    _EndComposition(_pEditSessionContext, TRUE);
  _FinalizeComposition();
  if (_cand) {
    _cand->DetachOwner();
    _cand.reset();
  }
  client_.disconnect();
  _pEditSessionContext.reset();
  _ResetPendingUI(true);
  key_dispatch_.reset();
  _fCUASWorkaroundTested = _fCUASWorkaroundEnabled = FALSE;
  _async_edit = _committed = _isToOpenClose = FALSE;
  _status = {};
  pending_candidate_.clear_status();
  reconnect_state_.reset();
  _pThreadMgr.reset();
  _tfClientId = TF_CLIENTID_NULL;
  _deactivating = false;
  return S_OK;
}

STDMETHODIMP WeaselTSF::ActivateEx(ITfThreadMgr* pThreadMgr,
                                   TfClientId tfClientId,
                                   DWORD /*dwFlags*/) {
  if (!pThreadMgr || _pThreadMgr || _deactivating)
    return E_INVALIDARG;
  const auto fail = [this](HRESULT hr) {
    Deactivate();
    return hr;
  };
  try {
    _cand.attach(new CCandidateList(this));
    ++_activationGeneration;
    TSF_TRACE("Activate", TSF_OBJECT(this),
              TraceLoggingUInt64(ActivationGeneration(), "activation"));
    weasel::load_log_level();
    _pThreadMgr = pThreadMgr;
    _tfClientId = tfClientId;
    wil::com_ptr_nothrow<ITfDocumentMgr> focus;

    if (!_InitThreadMgrEventSink() || !IsActive())
      return fail(E_FAIL);
    if (_pThreadMgr->GetFocus(focus.put()) == S_OK && focus)
      _InitTextEditSink(focus);
    if (!IsActive() || !_InitKeyEventSink() || !IsActive())
      return fail(E_FAIL);
    // Some applications do not provide display attribute information.
    _InitDisplayAttributeGuidAtom();
    if (!IsActive() || !_InitLanguageBar() || !IsActive())
      return fail(E_FAIL);
    if (!_IsKeyboardOpen())
      _SetKeyboardOpen(TRUE);
    if (!IsActive() || !_InitCompartment() || !IsActive() ||
        !_InitThreadFocusSink() || !IsActive())
      return fail(E_FAIL);
    _EnsureServerConnected();
    return S_OK;
  } catch (const std::bad_alloc&) {
    return fail(E_OUTOFMEMORY);
  } catch (...) {
    return fail(E_FAIL);
  }
}

STDMETHODIMP WeaselTSF::OnSetThreadFocus() {
  TSF_TRACE("ThreadFocusIn", TSF_OBJECT(this),
            TraceLoggingUInt64(FocusGeneration(), "focus"));
  if (!IsActive())
    return S_OK;
  std::wstring _ToggleImeOnOpenClose{};
  weasel::read_registry_string(HKEY_CURRENT_USER, L"Software\\Rime\\weasel",
                               L"ToggleImeOnOpenClose", _ToggleImeOnOpenClose);
  _isToOpenClose = (_ToggleImeOnOpenClose == L"yes");
  if (_EnsureServerConnected() && IsActive()) {
    client_.process_key_event(weasel::key_event{});
    weasel::response_parser parser(nullptr, nullptr, &_status, nullptr,
                                   &_cand->style());
    bool ok = client_.get_response_data(std::ref(parser));
    if (ok)
      _UpdateLanguageBar(_status);
  }
  return S_OK;
}
STDMETHODIMP WeaselTSF::OnKillThreadFocus() {
  TSF_TRACE("ThreadFocusOut", TSF_OBJECT(this),
            TraceLoggingUInt64(FocusGeneration(), "focus"));
  if (IsActive())
    _AbortComposition();
  return S_OK;
}
BOOL WeaselTSF::_InitThreadFocusSink() {
  return SUCCEEDED(
      _threadFocusSink.advise(_pThreadMgr.get(), IID_ITfThreadFocusSink,
                              static_cast<ITfThreadFocusSink*>(this)));
}

void WeaselTSF::_UninitThreadFocusSink() {
  _threadFocusSink.reset();
}

STDMETHODIMP WeaselTSF::OnActivated(REFCLSID clsid,
                                    REFGUID guidProfile,
                                    BOOL isActivated) {
  if (!IsActive() || !IsEqualCLSID(clsid, c_clsidTextService)) {
    return S_OK;
  }

  if (isActivated) {
    _ShowLanguageBar(TRUE);
    _UpdateLanguageBar(_status);
  } else {
    _DeleteCandidateList();
    _ShowLanguageBar(FALSE);
  }
  return S_OK;
}
