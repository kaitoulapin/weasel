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

static BOOL is_range_covered(TfEditCookie ec,
                             ITfRange* range_test,
                             ITfRange* range_cover) {
  LONG comparison = 0;
  const auto start =
      range_cover->CompareStart(ec, range_test, TF_ANCHOR_START, &comparison);
  TSF_TRACE("CompareStart", TSF_VALUE(start, "hr"),
            TSF_VALUE(comparison, "comparison"));
  if (start != S_OK || comparison > 0)
    return FALSE;
  comparison = 0;
  const auto end =
      range_cover->CompareEnd(ec, range_test, TF_ANCHOR_END, &comparison);
  TSF_TRACE("CompareEnd", TSF_VALUE(end, "hr"),
            TSF_VALUE(comparison, "comparison"));
  if (end != S_OK || comparison < 0)
    return FALSE;
  return TRUE;
}

STDMETHODIMP tsf_service::OnEndEdit(ITfContext* document,
                                    TfEditCookie read_cookie,
                                    ITfEditRecord* edit_record) {
  if (!is_active() || document != text_edit_sink_context_.get())
    return S_OK;
  BOOL selection_changed = FALSE;

  /* did the selection change? */
  const auto selection_status =
      edit_record->GetSelectionStatus(&selection_changed);
  TSF_TRACE(
      "OnEndEdit", TSF_OBJECT(this), TraceLoggingPointer(document, "context"),
      TraceLoggingPointer(active_composition_.current().get(), "composition"),
      TraceLoggingUInt64(composition_generation(), "generation"),
      TraceLoggingUInt64(focus_generation(), "focus"),
      TSF_VALUE(selection_status, "hr"),
      TSF_VALUE(selection_changed, "selection_changed"),
      TSF_VALUE(status_.composing, "engine_composing"));
  if (selection_status == S_OK && selection_changed) {
    if (is_composing()) {
      /* if the caret moves out of composition range, stop the composition */
      TF_SELECTION selection{};
      ULONG fetched = 0;

      const auto selection_hr = document->GetSelection(
          read_cookie, TF_DEFAULT_SELECTION, 1, &selection, &fetched);
      TSF_TRACE("GetSelection", TSF_OBJECT(this), TSF_VALUE(selection_hr, "hr"),
                TSF_VALUE(fetched, "fetched"));
      if (selection_hr == S_OK && fetched == 1) {
        wil::com_ptr_nothrow<ITfRange> selection_range;
        selection_range.attach(selection.range);
        auto composition = active_composition_.current();
        wil::com_ptr_nothrow<ITfRange> range;
        if (composition && selection_range) {
          const auto range_hr = composition->GetRange(range.put());
          TSF_TRACE("GetCompositionRange", TSF_OBJECT(this),
                    TSF_VALUE(range_hr, "hr"));
          if (range_hr == S_OK && range &&
              !is_range_covered(read_cookie, selection_range.get(),
                                range.get())) {
            TSF_TRACE(
                "SelectionOutsideComposition", TSF_OBJECT(this),
                TraceLoggingUInt64(composition_generation(), "generation"));
            end_composition(document, true);
          }
        }
      }
    }
  }

  /* text modification? */
  wil::com_ptr_nothrow<IEnumTfRanges> text_changes;
  if (edit_record->GetTextAndPropertyUpdates(TF_GTP_INCL_TEXT, nullptr, 0,
                                             text_changes.put()) == S_OK &&
      text_changes) {
    wil::com_ptr_nothrow<ITfRange> changed_range;
    text_changes->Next(1, changed_range.put(), nullptr);
  }
  return S_OK;
}

STDMETHODIMP tsf_service::OnLayoutChange(ITfContext* document,
                                         TfLayoutCode lcode,
                                         ITfContextView* context_view) {
  TSF_TRACE("LayoutChange", TSF_OBJECT(this),
            TraceLoggingPointer(document, "context"),
            TraceLoggingPointer(context_view, "view"),
            TSF_VALUE(static_cast<int>(lcode), "code"),
            TraceLoggingUInt64(candidate_position_revision(), "revision"));
  if (!is_active() ||
      (!is_composing() && !pending_candidate_.presentation().pending()))
    return S_OK;

  if (document != text_edit_sink_context_)
    return S_OK;

  if (lcode == TF_LC_CHANGE)
    update_composition_window(document);
  return S_OK;
}

BOOL tsf_service::init_text_edit_sink(
    wil::com_ptr_nothrow<ITfDocumentMgr> document_manager) {
  // Edit and layout advice may succeed independently. Always retire both.
  text_edit_sink_.reset();
  text_layout_sink_.reset();
  text_edit_sink_context_.reset();

  if (!document_manager)
    return TRUE;
  if (!is_active())
    return FALSE;
  if (document_manager->GetTop(text_edit_sink_context_.put()) != S_OK)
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
