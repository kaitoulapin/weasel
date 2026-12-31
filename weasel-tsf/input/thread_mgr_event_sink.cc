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

STDMETHODIMP tsf_service::OnInitDocumentMgr(ITfDocumentMgr* document) {
  return S_OK;
}

STDMETHODIMP tsf_service::OnUninitDocumentMgr(ITfDocumentMgr* document) {
  return S_OK;
}

STDMETHODIMP tsf_service::OnSetFocus(ITfDocumentMgr* focused_document,
                                     ITfDocumentMgr* previous_document) {
  if (!is_active())
    return S_OK;
  const bool changed = focused_document != previous_document;
  TSF_TRACE("DocumentFocus", TSF_OBJECT(this), TSF_VALUE(changed, "changed"),
            TraceLoggingUInt64(focus_generation(), "focus"));
  if (changed)
    reset_pending_ui(true);
  const auto focus = focus_generation();
  init_text_edit_sink(focused_document);
  if (!is_current_focus_generation(focus))
    return S_OK;

  // Every document transition retires the previous owner and caret, even
  // if the old context no longer supplies its document manager.
  if (changed) {
    auto candidate = candidate_list_;
    if (candidate)
      candidate->end_ui();
    return S_OK;
  }

  wil::com_ptr_nothrow<ITfDocumentMgr> candidate_document;
  wil::com_ptr_nothrow<ITfContext> context = get_ui_context_document();
  if ((nullptr != context) &&
      SUCCEEDED(context->GetDocumentMgr(candidate_document.put()))) {
    if (candidate_document != focused_document) {
      hide_ui();
    } else {
      show_ui();
    }
  }

  return S_OK;
}

STDMETHODIMP tsf_service::OnPushContext(ITfContext* context) {
  return S_OK;
}

STDMETHODIMP tsf_service::OnPopContext(ITfContext* context) {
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
