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

static BOOL IsRangeCovered(TfEditCookie ec,
                           ITfRange* pRangeTest,
                           ITfRange* pRangeCover) {
  LONG lResult = 0;
  const auto start =
      pRangeCover->CompareStart(ec, pRangeTest, TF_ANCHOR_START, &lResult);
  TSF_TRACE("CompareStart", TSF_VALUE(start, "hr"),
            TSF_VALUE(lResult, "comparison"));
  if (start != S_OK || lResult > 0)
    return FALSE;
  lResult = 0;
  const auto end =
      pRangeCover->CompareEnd(ec, pRangeTest, TF_ANCHOR_END, &lResult);
  TSF_TRACE("CompareEnd", TSF_VALUE(end, "hr"),
            TSF_VALUE(lResult, "comparison"));
  if (end != S_OK || lResult < 0)
    return FALSE;
  return TRUE;
}

STDMETHODIMP tsf_service::OnEndEdit(ITfContext* pContext,
                                    TfEditCookie ecReadOnly,
                                    ITfEditRecord* pEditRecord) {
  if (!is_active() || pContext != text_edit_sink_context_.get())
    return S_OK;
  BOOL fSelectionChanged = FALSE;
  IEnumTfRanges* pEnumTextChanges;
  ITfRange* pRange;

  /* did the selection change? */
  const auto selection_status =
      pEditRecord->GetSelectionStatus(&fSelectionChanged);
  TSF_TRACE(
      "OnEndEdit", TSF_OBJECT(this), TraceLoggingPointer(pContext, "context"),
      TraceLoggingPointer(active_composition_.current().get(), "composition"),
      TraceLoggingUInt64(composition_generation(), "generation"),
      TraceLoggingUInt64(focus_generation(), "focus"),
      TSF_VALUE(selection_status, "hr"),
      TSF_VALUE(fSelectionChanged, "selection_changed"),
      TSF_VALUE(status_.composing, "engine_composing"));
  if (selection_status == S_OK && fSelectionChanged) {
    if (is_composing()) {
      /* if the caret moves out of composition range, stop the composition */
      TF_SELECTION tfSelection{};
      ULONG cFetched = 0;

      const auto selection_hr = pContext->GetSelection(
          ecReadOnly, TF_DEFAULT_SELECTION, 1, &tfSelection, &cFetched);
      TSF_TRACE("GetSelection", TSF_OBJECT(this), TSF_VALUE(selection_hr, "hr"),
                TSF_VALUE(cFetched, "fetched"));
      if (selection_hr == S_OK && cFetched == 1) {
        wil::com_ptr_nothrow<ITfRange> selectionRange;
        selectionRange.attach(tfSelection.range);
        auto composition = active_composition_.current();
        wil::com_ptr_nothrow<ITfRange> range;
        if (composition && selectionRange) {
          const auto range_hr = composition->GetRange(range.put());
          TSF_TRACE("GetCompositionRange", TSF_OBJECT(this),
                    TSF_VALUE(range_hr, "hr"));
          if (range_hr == S_OK && range &&
              !IsRangeCovered(ecReadOnly, selectionRange.get(), range.get())) {
            TSF_TRACE(
                "SelectionOutsideComposition", TSF_OBJECT(this),
                TraceLoggingUInt64(composition_generation(), "generation"));
            end_composition(pContext, true);
          }
        }
      }
    }
  }

  /* text modification? */
  if (pEditRecord->GetTextAndPropertyUpdates(TF_GTP_INCL_TEXT, NULL, 0,
                                             &pEnumTextChanges) == S_OK) {
    if (pEnumTextChanges->Next(1, &pRange, NULL) == S_OK) {
      pRange->Release();
    }
    pEnumTextChanges->Release();
  }
  return S_OK;
}

STDMETHODIMP tsf_service::OnLayoutChange(ITfContext* pContext,
                                         TfLayoutCode lcode,
                                         ITfContextView* pContextView) {
  TSF_TRACE("LayoutChange", TSF_OBJECT(this),
            TraceLoggingPointer(pContext, "context"),
            TraceLoggingPointer(pContextView, "view"),
            TSF_VALUE(static_cast<int>(lcode), "code"),
            TraceLoggingUInt64(candidate_position_revision(), "revision"));
  if (!is_active() ||
      (!is_composing() && !pending_candidate_.presentation().pending()))
    return S_OK;

  if (pContext != text_edit_sink_context_)
    return S_OK;

  if (lcode == TF_LC_CHANGE)
    update_composition_window(pContext);
  return S_OK;
}

BOOL tsf_service::init_text_edit_sink(
    wil::com_ptr_nothrow<ITfDocumentMgr> pDocMgr) {
  // Edit and layout advice may succeed independently. Always retire both.
  text_edit_sink_.reset();
  text_layout_sink_.reset();
  text_edit_sink_context_.reset();

  if (!pDocMgr)
    return TRUE;
  if (!is_active())
    return FALSE;
  if (pDocMgr->GetTop(text_edit_sink_context_.put()) != S_OK)
    return FALSE;
  if (!text_edit_sink_context_)
    return TRUE;
  auto context = text_edit_sink_context_;
  const bool edit = SUCCEEDED(text_edit_sink_.advise(
      context.get(), IID_ITfTextEditSink, static_cast<ITfTextEditSink*>(this)));
  const bool layout =
      is_active() && SUCCEEDED(text_layout_sink_.advise(
                         context.get(), IID_ITfTextLayoutSink,
                         static_cast<ITfTextLayoutSink*>(this)));
  if (!edit && !layout)
    text_edit_sink_context_.reset();
  return edit || layout;
}
