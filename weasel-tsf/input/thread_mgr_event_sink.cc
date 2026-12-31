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

STDMETHODIMP tsf_service::OnInitDocumentMgr(ITfDocumentMgr* pDocMgr) {
  return S_OK;
}

STDMETHODIMP tsf_service::OnUninitDocumentMgr(ITfDocumentMgr* pDocMgr) {
  return S_OK;
}

STDMETHODIMP tsf_service::OnSetFocus(ITfDocumentMgr* pDocMgrFocus,
                                     ITfDocumentMgr* pDocMgrPrevFocus) {
  if (!is_active())
    return S_OK;
  const bool changed = pDocMgrFocus != pDocMgrPrevFocus;
  TSF_TRACE("DocumentFocus", TSF_OBJECT(this), TSF_VALUE(changed, "changed"),
            TraceLoggingUInt64(focus_generation(), "focus"));
  if (changed)
    reset_pending_ui(true);
  const auto focus = focus_generation();
  init_text_edit_sink(pDocMgrFocus);
  if (!is_current_focus_generation(focus))
    return S_OK;

  // Every document transition retires the previous owner and caret, even
  // if the old context no longer supplies its document manager.
  if (changed) {
    auto candidate = candidate_list_;
    if (candidate)
      candidate->EndUI();
    return S_OK;
  }

  wil::com_ptr_nothrow<ITfDocumentMgr> pCandidateListDocumentMgr;
  wil::com_ptr_nothrow<ITfContext> pTfContext = get_ui_context_document();
  if ((nullptr != pTfContext) &&
      SUCCEEDED(pTfContext->GetDocumentMgr(pCandidateListDocumentMgr.put()))) {
    if (pCandidateListDocumentMgr != pDocMgrFocus) {
      hide_ui();
    } else {
      show_ui();
    }
  }

  return S_OK;
}

STDMETHODIMP tsf_service::OnPushContext(ITfContext* pContext) {
  return S_OK;
}

STDMETHODIMP tsf_service::OnPopContext(ITfContext* pContext) {
  return S_OK;
}

BOOL tsf_service::init_thread_mgr_event_sink() {
  return SUCCEEDED(
      thread_mgr_sink_.advise(thread_mgr_.get(), IID_ITfThreadMgrEventSink,
                              static_cast<ITfThreadMgrEventSink*>(this)));
}

void tsf_service::uninit_thread_mgr_event_sink() {
  thread_mgr_sink_.reset();
}
