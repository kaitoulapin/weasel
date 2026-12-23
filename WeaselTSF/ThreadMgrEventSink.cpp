#include <windows.h>
#include <msctf.h>
#include <wil/com.h>
#include "WeaselTSF.h"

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
  _InitTextEditSink(pDocMgrFocus);
  if (!IsActive())
    return S_OK;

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
