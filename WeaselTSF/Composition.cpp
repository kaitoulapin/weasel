#include <windows.h>
#include <msctf.h>
#include <wil/com.h>
#include "WeaselTSF.h"
#include "EditSession.h"
#include "ResponseParser.h"
#include "CandidateList.h"

import std;

/* Start Composition */
class CStartCompositionEditSession : public CEditSession {
 public:
  CStartCompositionEditSession(wil::com_ptr_nothrow<WeaselTSF> pTextService,
                               wil::com_ptr_nothrow<ITfContext> pContext,
                               BOOL fCUASWorkaroundEnabled)
      : CEditSession(pTextService, pContext) {
    _fCUASWorkaroundEnabled = fCUASWorkaroundEnabled;
  }

  /* ITfEditSession */
  STDMETHODIMP DoEditSession(TfEditCookie ec);

 private:
  BOOL _fCUASWorkaroundEnabled;
};

STDMETHODIMP CStartCompositionEditSession::DoEditSession(TfEditCookie ec) {
  if (!IsCurrentActivation())
    return S_OK;
  HRESULT hr = E_FAIL;
  wil::com_ptr_nothrow<ITfInsertAtSelection> pInsertAtSelection;
  wil::com_ptr_nothrow<ITfRange> pRangeComposition;
  if (_pContext->QueryInterface(IID_ITfInsertAtSelection,
                                pInsertAtSelection.put_void()) != S_OK)
    return hr;
  if (pInsertAtSelection->InsertTextAtSelection(
          ec, TF_IAS_QUERYONLY, NULL, 0, pRangeComposition.put()) != S_OK)
    return hr;

  wil::com_ptr_nothrow<ITfContextComposition> pContextComposition;
  wil::com_ptr_nothrow<ITfComposition> pComposition;
  if (_pContext->QueryInterface(IID_ITfContextComposition,
                                pContextComposition.put_void()) != S_OK)
    return hr;
  if ((pContextComposition->StartComposition(ec, pRangeComposition.get(),
                                             _pTextService.get(),
                                             pComposition.put()) == S_OK) &&
      (pComposition != nullptr)) {
    if (!IsCurrentActivation()) {
      pComposition->EndComposition(ec);
      return S_OK;
    }
    _pTextService->_SetComposition(pComposition);

    /* set selection */
    TF_SELECTION tfSelection;
    pRangeComposition->Collapse(ec, TF_ANCHOR_END);
    tfSelection.range = pRangeComposition.get();
    tfSelection.style.ase = TF_AE_NONE;
    tfSelection.style.fInterimChar = FALSE;
    _pContext->SetSelection(ec, 1, &tfSelection);

    // The old composition's range is still visible while its asynchronous
    // end session is pending. Position only after the new composition has
    // actually been created, not from the response handler's stale range.
    _pTextService->_UpdateCompositionWindow(_pContext);
  }

  return hr;
}

void WeaselTSF::_StartComposition(wil::com_ptr_nothrow<ITfContext> pContext,
                                  BOOL fCUASWorkaroundEnabled) {
  if (!IsActive() || !pContext || !_cand)
    return;
  auto candidate = _cand;
  const auto generation = ActivationGeneration();
  wil::com_ptr_nothrow<CStartCompositionEditSession>
      pStartCompositionEditSession;
  pStartCompositionEditSession.attach(
      new CStartCompositionEditSession(this, pContext, fCUASWorkaroundEnabled));
  candidate->StartUI();
  if (pStartCompositionEditSession != nullptr &&
      IsActiveGeneration(generation)) {
    HRESULT hr;
    pContext->RequestEditSession(_tfClientId,
                                 pStartCompositionEditSession.get(),
                                 TF_ES_ASYNCDONTCARE | TF_ES_READWRITE, &hr);
  }
}

/* End Composition */
class CEndCompositionEditSession : public CEditSession {
 public:
  CEndCompositionEditSession(wil::com_ptr_nothrow<WeaselTSF> pTextService,
                             wil::com_ptr_nothrow<ITfContext> pContext,
                             wil::com_ptr_nothrow<ITfComposition> pComposition,
                             BOOL clear = TRUE)
      : CEditSession(pTextService, pContext), _clear(clear) {
    _pComposition = pComposition;
  }

  /* ITfEditSession */
  STDMETHODIMP DoEditSession(TfEditCookie ec);

 private:
  wil::com_ptr_nothrow<ITfComposition> _pComposition;
  BOOL _clear;
};

STDMETHODIMP CEndCompositionEditSession::DoEditSession(TfEditCookie ec) {
  /* Clear the dummy text we set before, if any. */
  if (_pComposition == nullptr)
    return S_OK;
  // Avoid null pointer dereference
  if (!_pTextService || !_pContext)
    return S_OK;

  // Use the captured old composition, not the service's potentially newer
  // composition (or its cleared pointer after Deactivate).
  _pTextService->_ClearCompositionDisplayAttributes(ec, _pContext.get(),
                                                    _pComposition.get());

  wil::com_ptr_nothrow<ITfRange> pCompositionRange;
  if (_clear && _pComposition->GetRange(pCompositionRange.put()) == S_OK)
    pCompositionRange->SetText(ec, 0, L"", 0);

  // Drop ownership before EndComposition(). Some applications notify
  // OnCompositionTerminated synchronously while the old composition ends.
  // Keeping it as the current composition makes that normal notification
  // look like an external abort and can clear a new Rime composition during
  // auto-commit.
  if (_pTextService &&
      _pTextService->_IsCurrentComposition(_pComposition.get()))
    _pTextService->_FinalizeComposition();
  _pComposition->EndComposition(ec);
  return S_OK;
}

void WeaselTSF::_EndComposition(wil::com_ptr_nothrow<ITfContext> pContext,
                                BOOL clear,
                                BOOL endUI) {
  auto composition = _pComposition;
  auto candidate = _cand;
  const auto generation = ActivationGeneration();
  const auto client = _tfClientId;
  const bool teardown = _deactivating;
  if (endUI && candidate)
    candidate->EndUI();
  if (!pContext || !composition || client == TF_CLIENTID_NULL ||
      (!teardown && !IsActiveGeneration(generation)))
    return;
  wil::com_ptr_nothrow<CEndCompositionEditSession> edit;
  edit.attach(new (std::nothrow) CEndCompositionEditSession(
      this, pContext, composition, clear));
  if (edit) {
    HRESULT hr = E_FAIL;
    pContext->RequestEditSession(client, edit.get(),
                                 TF_ES_ASYNCDONTCARE | TF_ES_READWRITE, &hr);
  }
}

/* Get Text Extent */
class CGetTextExtentEditSession : public CEditSession {
 public:
  CGetTextExtentEditSession(wil::com_ptr_nothrow<WeaselTSF> pTextService,
                            wil::com_ptr_nothrow<ITfContext> pContext,
                            wil::com_ptr_nothrow<ITfContextView> pContextView,
                            wil::com_ptr_nothrow<ITfComposition> pComposition,
                            bool enhancedPosition)
      : CEditSession(pTextService, pContext) {
    _pContextView = pContextView;
    _pComposition = pComposition;
    _enhancedPosition = enhancedPosition;
  }

  /* ITfEditSession */
  STDMETHODIMP DoEditSession(TfEditCookie ec);

 private:
  wil::com_ptr_nothrow<ITfContextView> _pContextView;
  wil::com_ptr_nothrow<ITfComposition> _pComposition;
  bool _enhancedPosition;
};

STDMETHODIMP CGetTextExtentEditSession::DoEditSession(TfEditCookie ec) {
  if (!IsCurrentActivation())
    return S_OK;
  wil::com_ptr_nothrow<ITfInsertAtSelection> pInsertAtSelection;
  wil::com_ptr_nothrow<ITfRange> pRangeComposition;
  wil::com_ptr_nothrow<ITfRange> pRange;
  RECT rc;
  BOOL fClipped;
  TF_SELECTION selection{};
  ULONG nSelection = 0;

  if (FAILED(_pContext->QueryInterface(IID_ITfInsertAtSelection,
                                       pInsertAtSelection.put_void())))
    return E_FAIL;
  if (FAILED(_pContext->GetSelection(ec, TF_DEFAULT_SELECTION, 1, &selection,
                                     &nSelection)))
    return E_FAIL;

  wil::com_ptr_nothrow<ITfRange> selectionRange;
  selectionRange.attach(selection.range);
  if (_pComposition != nullptr &&
      _pComposition->GetRange(pRange.put()) == S_OK) {
    pRange->Collapse(ec, TF_ANCHOR_START);
  } else {
    // composition end
    // note: selection.range is always an empty range
    pRange = std::move(selectionRange);
  }

  if (pRange &&
      (_pContextView->GetTextExt(ec, pRange.get(), &rc, &fClipped)) == S_OK &&
      (rc.left != 0 || rc.top != 0)) {
    // get the foreground window pos and check if rc from GetTextExt is out of
    // window
    if (_enhancedPosition) {
      HWND hwnd;
      RECT rcForegroundWindow;
      hwnd = GetForegroundWindow();
      ::GetWindowRect(hwnd, &rcForegroundWindow);

      if (rc.left < rcForegroundWindow.left ||
          rc.left > rcForegroundWindow.right ||
          rc.top < rcForegroundWindow.top ||
          rc.top > rcForegroundWindow.bottom) {
        POINT pt;
        bool hasCaret = ::GetCaretPos(&pt);
        int offsetx = rcForegroundWindow.left - rc.left + (hasCaret ? pt.x : 0);
        int offsety = rcForegroundWindow.top - rc.top + (hasCaret ? pt.y : 0);
        rc.left += offsetx;
        rc.right += offsetx;
        rc.top += offsety;
        rc.bottom += offsety;
      }
    }
    if (IsCurrentActivation())
      _pTextService->_SetCompositionPosition(rc);
  }
  return S_OK;
}

/* Composition Window Handling */
BOOL WeaselTSF::_UpdateCompositionWindow(
    wil::com_ptr_nothrow<ITfContext> pContext) {
  if (!IsActive() || !pContext || !_cand)
    return FALSE;
  wil::com_ptr_nothrow<ITfContextView> pContextView;
  if (pContext->GetActiveView(pContextView.put()) != S_OK || !pContextView)
    return FALSE;
  wil::com_ptr_nothrow<CGetTextExtentEditSession> pEditSession;
  pEditSession.attach(
      new CGetTextExtentEditSession(this, pContext, pContextView, _pComposition,
                                    _cand->style().enhanced_position));
  if (pEditSession == nullptr) {
    return FALSE;
  }
  HRESULT hr = E_FAIL;
  return SUCCEEDED(pContext->RequestEditSession(
             _tfClientId, pEditSession.get(), TF_ES_ASYNCDONTCARE | TF_ES_READ,
             &hr)) &&
         SUCCEEDED(hr);
}

void WeaselTSF::_SetCompositionPosition(const RECT& rc) {
  if (!IsActive() || !_cand)
    return;
  /* Test if rect is valid.
   * If it is invalid during CUAS test, we need to apply CUAS workaround */
  if (!_fCUASWorkaroundTested) {
    _fCUASWorkaroundTested = TRUE;
    if (rc.top == rc.bottom) {
      _fCUASWorkaroundEnabled = TRUE;
      return;
    }
  }
  RECT _rc;
  _rc.left = _rc.right = rc.left;
  _rc.top = _rc.bottom = rc.bottom;
  m_client.UpdateInputPosition(rc);
  _cand->UpdateInputPosition(rc);
  _FlushPendingUI();
}

void WeaselTSF::_FlushPendingUI() {
  if (!IsActive() || !_hasPendingUI || !_pendingUIContext)
    return;
  auto context = std::move(_pendingUIContext);
  auto status = _pendingUIStatus;
  _hasPendingUI = false;
  _UpdateUI(*context, status);
}

/* Inline Preedit */
class CInlinePreeditEditSession : public CEditSession {
 public:
  CInlinePreeditEditSession(wil::com_ptr_nothrow<WeaselTSF> pTextService,
                            wil::com_ptr_nothrow<ITfContext> pContext,
                            wil::com_ptr_nothrow<ITfComposition> pComposition,
                            const std::shared_ptr<weasel::Context> context)
      : CEditSession(pTextService, pContext),
        _pComposition(pComposition),
        _context(context) {}

  /* ITfEditSession */
  STDMETHODIMP DoEditSession(TfEditCookie ec);

 private:
  wil::com_ptr_nothrow<ITfComposition> _pComposition;
  const std::shared_ptr<weasel::Context> _context;
};

STDMETHODIMP CInlinePreeditEditSession::DoEditSession(TfEditCookie ec) {
  if (!IsCurrentActivation() ||
      !_pTextService->_IsCurrentComposition(_pComposition.get()))
    return S_OK;
  std::wstring preedit = _context->preedit.str;

  wil::com_ptr_nothrow<ITfRange> pRangeComposition;
  if (_pComposition == nullptr)
    return E_FAIL;
  if ((_pComposition->GetRange(pRangeComposition.put())) != S_OK)
    return E_FAIL;

  if ((pRangeComposition->SetText(ec, 0, preedit.c_str(),
                                  static_cast<LONG>(preedit.length()))) != S_OK)
    return E_FAIL;

  if (!IsCurrentActivation())
    return S_OK;
  /* TODO: Check the availability and correctness of these values */
  int sel_cursor = -1;
  for (size_t i = 0; i < _context->preedit.attributes.size(); i++) {
    if (_context->preedit.attributes.at(i).type == weasel::HIGHLIGHTED) {
      sel_cursor = _context->preedit.attributes.at(i).range.cursor;
      break;
    }
  }

  _pTextService->_SetCompositionDisplayAttributes(ec, _pContext.get(),
                                                  pRangeComposition.get());

  /* Set caret */
  LONG cch;
  TF_SELECTION tfSelection;
  if (sel_cursor < 0) {
    pRangeComposition->Collapse(ec, TF_ANCHOR_END);
  } else {
    pRangeComposition->Collapse(ec, TF_ANCHOR_START);
    pRangeComposition->ShiftStart(ec, sel_cursor, &cch, NULL);
  }
  tfSelection.range = pRangeComposition.get();
  tfSelection.style.ase = TF_AE_NONE;
  tfSelection.style.fInterimChar = FALSE;
  _pContext->SetSelection(ec, 1, &tfSelection);

  return S_OK;
}

BOOL WeaselTSF::_ShowInlinePreedit(
    wil::com_ptr_nothrow<ITfContext> pContext,
    const std::shared_ptr<weasel::Context> context) {
  if (!IsActive() || !pContext)
    return FALSE;
  wil::com_ptr_nothrow<CInlinePreeditEditSession> pEditSession;
  pEditSession.attach(
      new CInlinePreeditEditSession(this, pContext, _pComposition, context));
  if (pEditSession != nullptr) {
    HRESULT hr;
    pContext->RequestEditSession(_tfClientId, pEditSession.get(),
                                 TF_ES_ASYNCDONTCARE | TF_ES_READWRITE, &hr);
  }
  return TRUE;
}

/* Update Composition */
class CInsertTextEditSession : public CEditSession {
 public:
  CInsertTextEditSession(wil::com_ptr_nothrow<WeaselTSF> pTextService,
                         wil::com_ptr_nothrow<ITfContext> pContext,
                         wil::com_ptr_nothrow<ITfComposition> pComposition,
                         const std::wstring& text)
      : CEditSession(pTextService, pContext),
        _text(text),
        _pComposition(pComposition) {}

  /* ITfEditSession */
  STDMETHODIMP DoEditSession(TfEditCookie ec);

 private:
  std::wstring _text;
  wil::com_ptr_nothrow<ITfComposition> _pComposition;
};

STDMETHODIMP CInsertTextEditSession::DoEditSession(TfEditCookie ec) {
  wil::com_ptr_nothrow<ITfRange> pRange;
  TF_SELECTION tfSelection;
  HRESULT hRet = S_OK;

  if (_pComposition == nullptr)
    return E_FAIL;
  if (FAILED(_pComposition->GetRange(pRange.put())))
    return E_FAIL;

  if (FAILED(pRange->SetText(ec, 0, _text.c_str(),
                             static_cast<LONG>(_text.length()))))
    return E_FAIL;

  /* update the selection to an insertion point just past the inserted text. */
  pRange->Collapse(ec, TF_ANCHOR_END);

  tfSelection.range = pRange.get();
  tfSelection.style.ase = TF_AE_NONE;
  tfSelection.style.fInterimChar = FALSE;

  _pContext->SetSelection(ec, 1, &tfSelection);

  return hRet;
}

BOOL WeaselTSF::_InsertText(wil::com_ptr_nothrow<ITfContext> pContext,
                            const std::wstring& text) {
  if (!IsActive() || !pContext)
    return FALSE;
  CInsertTextEditSession* pEditSession;
  HRESULT hr;

  if ((pEditSession = new CInsertTextEditSession(this, pContext, _pComposition,
                                                 text)) != NULL) {
    pContext->RequestEditSession(_tfClientId, pEditSession,
                                 TF_ES_ASYNCDONTCARE | TF_ES_READWRITE, &hr);
    pEditSession->Release();
  }

  return TRUE;
}

// A TSF asynchronous request can outlive its activation or be delivered after
// another context became current. Capture both instead of submitting the
// mutable service object itself as the edit session.
class CResponseEditSession : public CEditSession {
 public:
  using CEditSession::CEditSession;
  STDMETHODIMP DoEditSession(TfEditCookie ec) override {
    if (!IsCurrentActivation())
      return S_OK;
    return _pTextService->HandleResponse(ec, _pContext);
  }
};

void WeaselTSF::_UpdateComposition(wil::com_ptr_nothrow<ITfContext> pContext) {
  if (!IsActive() || !pContext)
    return;
  _pEditSessionContext = pContext;
  wil::com_ptr_nothrow<CResponseEditSession> session;
  session.attach(new CResponseEditSession(this, pContext));
  HRESULT hr = E_FAIL;
  const auto generation = ActivationGeneration();
  const auto request = pContext->RequestEditSession(
      _tfClientId, session.get(), TF_ES_ASYNCDONTCARE | TF_ES_READWRITE, &hr);
  if (IsActiveGeneration(generation))
    _async_edit = SUCCEEDED(request) && hr == TF_S_ASYNC;
}

/* Composition State */
STDMETHODIMP WeaselTSF::OnCompositionTerminated(TfEditCookie ecWrite,
                                                ITfComposition* pComposition) {
  // NOTE:
  // This will be called when an edit session ended up with an empty composition
  // string, Even if it is closed normally. Silly M$.

  // EndComposition() may generate this callback for the composition we just
  // closed. Only an active, matching composition is an external termination.
  if (!IsActive() || !_IsCurrentComposition(pComposition))
    return S_OK;

  // A host may terminate the empty TSF composition used for a non-inline
  // preedit. Keep Rime's composing state; the next key will create a fresh
  // TSF composition. Only an inactive Rime session should be aborted here.
  if (_status.composing) {
    _FinalizeComposition();
    return S_OK;
  }

  _AbortComposition();
  return S_OK;
}

void WeaselTSF::_AbortComposition(bool clear, bool notify_engine) {
  if (!IsActive() || !_cand)
    return;
  auto candidate = _cand;
  if (notify_engine)
    m_client.ClearComposition();
  if (_IsComposing()) {
    _EndComposition(_pEditSessionContext, clear);
  } else {
    // The host may terminate the TSF composition before focus-loss cleanup.
    // End the candidate UI even when the composition pointer is already gone.
    candidate->EndUI();
  }
  _committed = TRUE;
  candidate->Destroy();
}

void WeaselTSF::_FinalizeComposition() {
  _pComposition = nullptr;
}

void WeaselTSF::_SetComposition(
    wil::com_ptr_nothrow<ITfComposition> pComposition) {
  _pComposition = pComposition;
}

BOOL WeaselTSF::_IsComposing() {
  return _pComposition != nullptr;
}

BOOL WeaselTSF::_IsCurrentComposition(ITfComposition* pComposition) {
  return _pComposition != nullptr && _pComposition.get() == pComposition;
}
