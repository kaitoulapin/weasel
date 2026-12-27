#include <windows.h>
#include <msctf.h>
#include <wil/com.h>
#include "WeaselTSF.h"

static BOOL IsRangeCovered(TfEditCookie ec,
                           ITfRange* pRangeTest,
                           ITfRange* pRangeCover) {
  LONG lResult;

  if (pRangeCover->CompareStart(ec, pRangeTest, TF_ANCHOR_START, &lResult) !=
          S_OK ||
      lResult > 0)
    return FALSE;
  if (pRangeCover->CompareEnd(ec, pRangeTest, TF_ANCHOR_END, &lResult) !=
          S_OK ||
      lResult < 0)
    return FALSE;
  return TRUE;
}

STDMETHODIMP WeaselTSF::OnEndEdit(ITfContext* pContext,
                                  TfEditCookie ecReadOnly,
                                  ITfEditRecord* pEditRecord) {
  if (!IsActive() || pContext != _pTextEditSinkContext.get())
    return S_OK;
  BOOL fSelectionChanged;
  IEnumTfRanges* pEnumTextChanges;
  ITfRange* pRange;

  /* did the selection change? */
  if (pEditRecord->GetSelectionStatus(&fSelectionChanged) == S_OK &&
      fSelectionChanged) {
    if (_IsComposing()) {
      /* if the caret moves out of composition range, stop the composition */
      TF_SELECTION tfSelection{};
      ULONG cFetched = 0;

      if (pContext->GetSelection(ecReadOnly, TF_DEFAULT_SELECTION, 1,
                                 &tfSelection, &cFetched) == S_OK &&
          cFetched == 1) {
        wil::com_ptr_nothrow<ITfRange> selectionRange;
        selectionRange.attach(tfSelection.range);
        auto composition = _pComposition;
        wil::com_ptr_nothrow<ITfRange> range;
        if (composition && selectionRange &&
            composition->GetRange(range.put()) == S_OK && range &&
            !IsRangeCovered(ecReadOnly, selectionRange.get(), range.get()))
          _EndComposition(pContext, true);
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

STDMETHODIMP WeaselTSF::OnLayoutChange(ITfContext* pContext,
                                       TfLayoutCode lcode,
                                       ITfContextView* pContextView) {
  if (!IsActive() || (!_IsComposing() && !_candidatePresentation.pending()))
    return S_OK;

  if (pContext != _pTextEditSinkContext)
    return S_OK;

  if (lcode == TF_LC_CHANGE)
    _UpdateCompositionWindow(pContext);
  return S_OK;
}

BOOL WeaselTSF::_InitTextEditSink(
    wil::com_ptr_nothrow<ITfDocumentMgr> pDocMgr) {
  // Edit and layout advice may succeed independently. Always retire both.
  _textEditSink.reset();
  _textLayoutSink.reset();
  _pTextEditSinkContext.reset();

  if (!pDocMgr)
    return TRUE;
  if (!IsActive())
    return FALSE;
  if (pDocMgr->GetTop(_pTextEditSinkContext.put()) != S_OK)
    return FALSE;
  if (!_pTextEditSinkContext)
    return TRUE;
  auto context = _pTextEditSinkContext;
  const bool edit = SUCCEEDED(_textEditSink.advise(
      context.get(), IID_ITfTextEditSink, static_cast<ITfTextEditSink*>(this)));
  const bool layout = IsActive() && SUCCEEDED(_textLayoutSink.advise(
                                        context.get(), IID_ITfTextLayoutSink,
                                        static_cast<ITfTextLayoutSink*>(this)));
  if (!edit && !layout)
    _pTextEditSinkContext.reset();
  return edit || layout;
}
