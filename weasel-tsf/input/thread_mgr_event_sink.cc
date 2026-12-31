module;
#include "../com/globals.h"
#include <ipc/model.h>
#include <windows.h>
#include <msctf.h>
#include <wil/com.h>
#include "../diagnostics/composition_trace.h"

module weasel.tsf;
import weasel.tsf.ipc_client;
import :service;
import :candidate;

STDMETHODIMP WeaselTSF::OnInitDocumentMgr(ITfDocumentMgr* pDocMgr) {
  return S_OK;
}

STDMETHODIMP WeaselTSF::OnUninitDocumentMgr(ITfDocumentMgr* pDocMgr) {
  return S_OK;
}

STDMETHODIMP WeaselTSF::OnSetFocus(ITfDocumentMgr* pDocMgrFocus,
                                   ITfDocumentMgr* pDocMgrPrevFocus) {
  if (!IsActive())
    return S_OK;
  const bool changed = pDocMgrFocus != pDocMgrPrevFocus;
  TSF_TRACE("DocumentFocus", TSF_OBJECT(this), TSF_VALUE(changed, "changed"),
            TraceLoggingUInt64(FocusGeneration(), "focus"));
  if (changed)
    _ResetPendingUI(true);
  const auto focus = FocusGeneration();
  _InitTextEditSink(pDocMgrFocus);
  if (!IsCurrentFocusGeneration(focus))
    return S_OK;

  // Every document transition retires the previous owner and caret, even
  // if the old context no longer supplies its document manager.
  if (changed) {
    auto candidate = _cand;
    if (candidate)
      candidate->EndUI();
    return S_OK;
  }

  wil::com_ptr_nothrow<ITfDocumentMgr> pCandidateListDocumentMgr;
  wil::com_ptr_nothrow<ITfContext> pTfContext = _GetUIContextDocument();
  if ((nullptr != pTfContext) &&
      SUCCEEDED(pTfContext->GetDocumentMgr(pCandidateListDocumentMgr.put()))) {
    if (pCandidateListDocumentMgr != pDocMgrFocus) {
      _HideUI();
    } else {
      _ShowUI();
    }
  }

  return S_OK;
}

STDMETHODIMP WeaselTSF::OnPushContext(ITfContext* pContext) {
  return S_OK;
}

STDMETHODIMP WeaselTSF::OnPopContext(ITfContext* pContext) {
  return S_OK;
}

BOOL WeaselTSF::_InitThreadMgrEventSink() {
  return SUCCEEDED(
      _threadMgrSink.advise(_pThreadMgr.get(), IID_ITfThreadMgrEventSink,
                            static_cast<ITfThreadMgrEventSink*>(this)));
}

void WeaselTSF::_UninitThreadMgrEventSink() {
  _threadMgrSink.reset();
}
