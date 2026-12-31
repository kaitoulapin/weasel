#include <windows.h>
#include <msctf.h>
#include <wil/com.h>
#include <cassert>
#include <WeaselIPCData.h>
#include <wil/resource.h>
#include <tlhelp32.h>
#include "weasel_tsf.h"
#include "diagnostics/composition_trace.h"
#include "candidate/candidate_list.h"
#include "language_bar/language_bar.h"
#include "input/compartment.h"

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
            TSF_VALUE(ActivationGeneration(), "activation"));
  _deactivating = true;
  _UninitThreadFocusSink();
  _UninitThreadMgrEventSink();
  _UninitKeyEventSink();
  _InitTextEditSink(nullptr);
  _UninitCompartment();
  _UninitLanguageBar();

  if (_pComposition && _pEditSessionContext)
    _EndComposition(_pEditSessionContext, TRUE);
  _FinalizeComposition();
  if (_cand) {
    _cand->DetachOwner();
    _cand.reset();
  }
  m_client.Disconnect();
  _pEditSessionContext.reset();
  _ResetPendingUI(true);
  _fTestKeyDownPending = _fTestKeyUpPending = FALSE;
  _fCUASWorkaroundTested = _fCUASWorkaroundEnabled = FALSE;
  _async_edit = _committed = _isToOpenClose = FALSE;
  _status = {};
  _pendingUIStatus = {};
  _reconnectRetries = 0;
  retry_reconnect_at_ = 0;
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
              TSF_VALUE(ActivationGeneration(), "activation"));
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
            TSF_VALUE(FocusGeneration(), "focus"));
  if (!IsActive())
    return S_OK;
  std::wstring _ToggleImeOnOpenClose{};
  weasel::read_registry_string(HKEY_CURRENT_USER, L"Software\\Rime\\weasel",
                               L"ToggleImeOnOpenClose", _ToggleImeOnOpenClose);
  _isToOpenClose = (_ToggleImeOnOpenClose == L"yes");
  if (_EnsureServerConnected() && IsActive()) {
    m_client.ProcessKeyEvent(0);
    weasel::ResponseParser parser(NULL, NULL, &_status, NULL, &_cand->style());
    bool ok = m_client.GetResponseData(std::ref(parser));
    if (ok)
      _UpdateLanguageBar(_status);
  }
  return S_OK;
}
STDMETHODIMP WeaselTSF::OnKillThreadFocus() {
  TSF_TRACE("ThreadFocusOut", TSF_OBJECT(this),
            TSF_VALUE(FocusGeneration(), "focus"));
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

void WeaselTSF::_Reconnect() {
  // Connect may resume the logical identity after a read-only timeout.
  // Disconnect is explicit teardown and must not be used on recovery.
  TSF_DIAGNOSTIC(const auto reconnect_start = ::GetTickCount64();)
  if (!m_client.Connect()) {
    TSF_TRACE("IpcReconnect", TSF_OBJECT(this),
              TSF_VALUE(::GetTickCount64() - reconnect_start, "elapsed_ms"),
              TSF_VALUE(m_client.last_transport_error(), "error"),
              TSF_VALUE(false, "connected"));
    return;
  }
  m_client.StartSession();
  TSF_TRACE("IpcReconnect", TSF_OBJECT(this),
            TSF_VALUE(::GetTickCount64() - reconnect_start, "elapsed_ms"),
            TSF_VALUE(m_client.last_transport_error(), "error"),
            TSF_VALUE(m_client.has_session(), "connected"));
  weasel::ResponseParser parser(NULL, NULL, &_status, NULL, &_cand->style());
  bool ok = m_client.GetResponseData(std::ref(parser));
  if (ok) {
    _UpdateLanguageBar(_status);
  }
}

bool WeaselTSF::_EnsureServerConnected() {
  if (!IsActive() || ::GetTickCount64() < retry_reconnect_at_)
    return false;
  if (!m_client.Echo()) {
    _Reconnect();
    if (!IsActive())
      return false;
    if (++_reconnectRetries >= 6) {
      const HANDLE rawMutex =
          CreateMutexW(nullptr, TRUE, L"WeaselDeployerExclusiveMutex");
      const auto mutexError = GetLastError();
      wil::unique_handle mutex(rawMutex);
      auto releaseMutex = wil::scope_exit([&] {
        if (mutex && mutexError != ERROR_ALREADY_EXISTS)
          ReleaseMutex(mutex.get());
      });
      const auto count_server_process = []() -> int {
        int count = 0;
        const HANDLE handle = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if (handle == INVALID_HANDLE_VALUE)
          return 0;
        wil::unique_handle snap(handle);
        PROCESSENTRY32 pe{};
        pe.dwSize = sizeof(pe);
        if (Process32First(snap.get(), &pe)) {
          do {
            if (_wcsicmp(pe.szExeFile, L"WeaselServer.exe") == 0)
              ++count;
          } while (Process32Next(snap.get(), &pe));
        }
        return count;
      };
      if (!m_client.Echo() && mutex && mutexError != ERROR_ALREADY_EXISTS &&
          !count_server_process()) {
        // launch_local_program does not wait for the child. Reconnect on the
        // next key/focus callback, not on a detached thread in another
        // apartment.
        weasel::launch_local_program(_GetRootDir(), L"WeaselServer.exe");
      }
      _reconnectRetries = 0;
    }
    if (!m_client.Echo()) {
      retry_reconnect_at_ = ::GetTickCount64() + 250;
      return false;
    }
  }
  _reconnectRetries = 0;
  retry_reconnect_at_ = 0;
  return true;
}
