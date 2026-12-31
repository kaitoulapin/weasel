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
import :edit_session;

import weasel.tsf.response_parser;

import std;

/* Start Composition */
class CStartCompositionEditSession : public CEditSession {
 public:
  CStartCompositionEditSession(
      wil::com_ptr_nothrow<tsf_service> pTextService,
      wil::com_ptr_nothrow<ITfContext> pContext,
      BOOL fCUASWorkaroundEnabled,
      TsfCompositionLifetime::Purpose purpose,
      std::optional<tsf_candidate_presentation::revision_type> pending_revision,
      bool discard_external)
      : CEditSession(pTextService, pContext),
        lifetime_(std::make_shared<TsfCompositionLifetime>(purpose,
                                                           discard_external)),
        pending_revision_(pending_revision) {
    cuas_workaround_enabled_ = fCUASWorkaroundEnabled;
  }

  /* ITfEditSession */
  STDMETHODIMP DoEditSession(TfEditCookie ec);

 private:
  BOOL cuas_workaround_enabled_;
  const std::shared_ptr<TsfCompositionLifetime> lifetime_;
  const std::optional<tsf_candidate_presentation::revision_type>
      pending_revision_;
};

STDMETHODIMP CStartCompositionEditSession::DoEditSession(TfEditCookie ec) {
  if (!IsCurrentFocus() ||
      (pending_revision_ && !_pTextService->is_pending_ui_revision(
                                _pContext.get(), *pending_revision_)))
    return S_OK;
  const auto create = [&]() -> HRESULT {
    wil::com_ptr_nothrow<ITfInsertAtSelection> insert;
    wil::com_ptr_nothrow<ITfRange> range;
    if (_pContext->QueryInterface(IID_ITfInsertAtSelection,
                                  insert.put_void()) != S_OK ||
        insert->InsertTextAtSelection(ec, TF_IAS_QUERYONLY, nullptr, 0,
                                      range.put()) != S_OK ||
        !range)
      return E_FAIL;

    wil::com_ptr_nothrow<ITfContextComposition> context_composition;
    wil::com_ptr_nothrow<ITfComposition> composition;
    if (_pContext->QueryInterface(IID_ITfContextComposition,
                                  context_composition.put_void()) != S_OK ||
        context_composition->StartComposition(
            ec, range.get(), _pTextService.get(), composition.put()) != S_OK ||
        !composition)
      return E_FAIL;
    if (!IsCurrentFocus() ||
        (pending_revision_ && !_pTextService->is_pending_ui_revision(
                                  _pContext.get(), *pending_revision_))) {
      composition->EndComposition(ec);
      return S_OK;
    }
    _pTextService->set_composition(composition, lifetime_);
    TF_SELECTION selection{};
    range->Collapse(ec, TF_ANCHOR_END);
    selection.range = range.get();
    selection.style.ase = TF_AE_NONE;
    selection.style.fInterimChar = FALSE;
    [[maybe_unused]] const auto selection_hr =
        _pContext->SetSelection(ec, 1, &selection);
    TSF_TRACE("SetSelection", TSF_OBJECT(_pTextService.get()),
              TSF_VALUE(selection_hr, "hr"));
    return S_OK;
  };
  const auto result = create();
  TSF_TRACE("CompositionStartResult", TSF_OBJECT(_pTextService.get()),
            TraceLoggingPointer(_pContext.get(), "context"),
            TSF_VALUE(_pTextService->composition_generation(), "generation"),
            TSF_VALUE(pending_revision_.value_or(0), "revision"),
            TSF_VALUE(pending_revision_.has_value(), "for_preedit"),
            TSF_VALUE(result, "hr"));

  // Temporary compositions used only to commit text must not publish the
  // next composition's candidate frame. A real start has the response ticket.
  // If a host refuses the start, retain the selection-extent fallback.
  if (pending_revision_ && IsCurrentFocus())
    _pTextService->prepare_pending_ui(ec, _pContext, *pending_revision_,
                                      SUCCEEDED(result));
  return result;
}

bool tsf_service::start_composition(
    wil::com_ptr_nothrow<ITfContext> pContext,
    BOOL fCUASWorkaroundEnabled,
    TsfCompositionLifetime::Purpose purpose,
    std::optional<tsf_candidate_presentation::revision_type> pending_revision,
    bool discard_external) {
  if (!is_active() || !pContext || !candidate_list_)
    return false;
  auto candidate = candidate_list_;
  const auto generation = activation_generation();
  const auto focus = focus_generation();
  wil::com_ptr_nothrow<CStartCompositionEditSession> session;
  session.attach(new CStartCompositionEditSession(
      this, pContext, fCUASWorkaroundEnabled, purpose, pending_revision,
      discard_external));
  candidate->start_ui();
  if (!session || !is_active_generation(generation) ||
      !is_current_focus_generation(focus))
    return false;
  HRESULT hr = E_FAIL;
  const auto requested = pContext->RequestEditSession(
      client_id_, session.get(), TF_ES_ASYNCDONTCARE | TF_ES_READWRITE, &hr);
  TSF_TRACE("CompositionStartRequested", TSF_OBJECT(this),
            TraceLoggingPointer(pContext.get(), "context"),
            TSF_VALUE(focus, "focus"),
            TSF_VALUE(pending_revision.value_or(0), "revision"),
            TSF_VALUE(pending_revision.has_value(), "for_preedit"),
            TSF_VALUE(requested, "request_hr"), TSF_VALUE(hr, "session_hr"));
  return SUCCEEDED(requested) && SUCCEEDED(hr);
}

/* End Composition */
class CEndCompositionEditSession : public CEditSession {
 public:
  CEndCompositionEditSession(wil::com_ptr_nothrow<tsf_service> pTextService,
                             wil::com_ptr_nothrow<ITfContext> pContext,
                             wil::com_ptr_nothrow<ITfComposition> pComposition,
                             std::shared_ptr<TsfCompositionLifetime> lifetime,
                             BOOL clear = TRUE)
      : CEditSession(pTextService, pContext),
        _pComposition(std::move(pComposition)),
        lifetime_(std::move(lifetime)),
        _clear(clear) {}

  /* ITfEditSession */
  STDMETHODIMP DoEditSession(TfEditCookie ec);

 private:
  wil::com_ptr_nothrow<ITfComposition> _pComposition;
  const std::shared_ptr<TsfCompositionLifetime> lifetime_;
  BOOL _clear;
};

STDMETHODIMP CEndCompositionEditSession::DoEditSession(TfEditCookie ec) {
  TSF_TRACE("EndEditSession", TSF_OBJECT(_pTextService.get()),
            TraceLoggingPointer(_pComposition.get(), "composition"),
            TSF_VALUE(_clear, "clear"));
  /* Clear the dummy text we set before, if any. */
  if (_pComposition == nullptr)
    return S_OK;
  // Avoid null pointer dereference
  if (!_pTextService || !_pContext || !lifetime_ || !lifetime_->begin_end())
    return S_OK;

  // Use the captured old composition, not the service's potentially newer
  // composition (or its cleared pointer after Deactivate).
  _pTextService->clear_composition_display_attributes(ec, _pContext.get(),
                                                      _pComposition.get());
  if (lifetime_->ended())
    return S_OK;

  wil::com_ptr_nothrow<ITfRange> pCompositionRange;
  if (_clear && _pComposition->GetRange(pCompositionRange.put()) == S_OK &&
      !lifetime_->ended() && pCompositionRange) {
    [[maybe_unused]] const auto hr = pCompositionRange->SetText(ec, 0, L"", 0);
    TSF_TRACE("ClearCompositionText", TSF_OBJECT(_pTextService.get()),
              TSF_VALUE(hr, "hr"));
  }

  if (lifetime_->ended())
    return S_OK;

  // Drop ownership before EndComposition(). Some applications notify
  // OnCompositionTerminated synchronously while the old composition ends.
  // Keeping it as the current composition makes that normal notification
  // look like an external abort and can clear a new Rime composition during
  // auto-commit.
  lifetime_->finish_end();
  if (_pTextService->is_current_composition(_pComposition.get()))
    _pTextService->finalize_composition();
  [[maybe_unused]] const auto end_hr = _pComposition->EndComposition(ec);
  TSF_TRACE("EndCompositionResult", TSF_OBJECT(_pTextService.get()),
            TraceLoggingPointer(_pComposition.get(), "composition"),
            TSF_VALUE(end_hr, "hr"));
  return S_OK;
}

void tsf_service::end_composition(wil::com_ptr_nothrow<ITfContext> pContext,
                                  BOOL clear,
                                  BOOL endUI TSF_TRACE_CALLER_DEF) {
  TSF_TRACE(
      "EndComposition", TSF_OBJECT(this),
      TraceLoggingPointer(active_composition_.current().get(), "composition"),
      TraceLoggingUInt64(composition_generation(), "generation"),
      TSF_VALUE(clear, "clear"), TSF_VALUE(endUI, "end_ui"),
      TraceLoggingString(caller.function_name(), "caller"),
      TSF_VALUE(caller.line(), "line"));
  auto composition = active_composition_.current();
  auto lifetime = active_composition_.lifetime();
  auto candidate = candidate_list_;
  const auto generation = activation_generation();
  const auto client = client_id_;
  const bool teardown = deactivating_;
  if (endUI && candidate)
    candidate->end_ui();
  if (!pContext || !composition || !lifetime || !lifetime->active() ||
      client == TF_CLIENTID_NULL ||
      (!teardown && !is_active_generation(generation)))
    return;
  wil::com_ptr_nothrow<CEndCompositionEditSession> edit;
  edit.attach(new (std::nothrow) CEndCompositionEditSession(
      this, pContext, composition, lifetime, clear));
  if (edit) {
    HRESULT hr = E_FAIL;
    [[maybe_unused]] const auto request = pContext->RequestEditSession(
        client, edit.get(), TF_ES_ASYNCDONTCARE | TF_ES_READWRITE, &hr);
    TSF_TRACE("EndCompositionRequested", TSF_OBJECT(this),
              TraceLoggingPointer(composition.get(), "composition"),
              TSF_VALUE(request, "request_hr"), TSF_VALUE(hr, "session_hr"));
  }
}

/* Get Text Extent */
class CGetTextExtentEditSession : public CEditSession {
 public:
  CGetTextExtentEditSession(wil::com_ptr_nothrow<tsf_service> pTextService,
                            wil::com_ptr_nothrow<ITfContext> pContext,
                            wil::com_ptr_nothrow<ITfContextView> pContextView,
                            wil::com_ptr_nothrow<ITfComposition> pComposition,
                            bool enhancedPosition,
                            tsf_candidate_presentation::revision_type revision)
      : CEditSession(pTextService, pContext), revision_(revision) {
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
  const tsf_candidate_presentation::revision_type revision_;
};

STDMETHODIMP CGetTextExtentEditSession::DoEditSession(TfEditCookie ec) {
  if (!IsCurrentFocus() ||
      !_pTextService->can_update_composition_position(revision_) ||
      (_pComposition &&
       !_pTextService->is_current_composition(_pComposition.get())) ||
      (!_pComposition && _pTextService->is_composing()))
    return S_OK;
  wil::com_ptr_nothrow<ITfInsertAtSelection> pInsertAtSelection;
  wil::com_ptr_nothrow<ITfRange> pRangeComposition;
  wil::com_ptr_nothrow<ITfRange> pRange;
  RECT rc{};
  BOOL fClipped = FALSE;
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
      _pComposition->GetRange(pRange.put()) == S_OK && pRange) {
    wil::com_ptr_nothrow<ITfContext> rangeContext;
    if (pRange->GetContext(rangeContext.put()) != S_OK ||
        rangeContext.get() != _pContext.get()) {
      // A composition can outlive a document focus transition. Never pass
      // its old range into the newly focused context's view.
      pRange.reset();
    } else {
      pRange->Collapse(ec, TF_ANCHOR_START);
    }
  }
  if (!pRange) {
    // A selection in this context is a valid fallback before composition
    // creation or after the old composition has ended.
    if (nSelection != 1)
      return S_OK;
    pRange = std::move(selectionRange);
  }

  const auto extent_hr =
      pRange ? _pContextView->GetTextExt(ec, pRange.get(), &rc, &fClipped)
             : E_FAIL;
  TSF_TRACE("TextExtent", TSF_OBJECT(_pTextService.get()),
            TraceLoggingPointer(_pContext.get(), "context"),
            TraceLoggingPointer(_pComposition.get(), "composition"),
            TraceLoggingPointer(_pContextView.get(), "view"),
            TSF_VALUE(revision_, "revision"), TSF_VALUE(extent_hr, "hr"),
            TSF_VALUE(fClipped, "clipped"), TSF_RECT(rc));
  if (pRange && extent_hr == S_OK &&
      (rc.left != 0 || rc.top != 0 || rc.right != 0 || rc.bottom != 0) &&
      rc.left <= rc.right && rc.top <= rc.bottom) {
    // get the foreground window pos and check if rc from GetTextExt is out of
    // window
    if (_enhancedPosition) {
      HWND hwnd = nullptr;
      RECT rcForegroundWindow{};
      // Prefer the active TSF view, not an unrelated foreground HWND from
      // a window switch while this asynchronous edit session was queued.
      if (SUCCEEDED(_pContextView->GetWnd(&hwnd)) && hwnd)
        hwnd = GetAncestor(hwnd, GA_ROOT);
      if (!hwnd)
        hwnd = GetForegroundWindow();
      if (hwnd && ::GetWindowRect(hwnd, &rcForegroundWindow) &&
          (rc.left < rcForegroundWindow.left ||
           rc.left > rcForegroundWindow.right ||
           rc.top < rcForegroundWindow.top ||
           rc.top > rcForegroundWindow.bottom)) {
        POINT pt;
        bool hasCaret = ::GetCaretPos(&pt);
        int offsetx = rcForegroundWindow.left - rc.left + (hasCaret ? pt.x : 0);
        int offsety = rcForegroundWindow.top - rc.top + (hasCaret ? pt.y : 0);
        rc.left += offsetx;
        rc.right += offsetx;
        rc.top += offsety;
        rc.bottom += offsety;
        TSF_TRACE("EnhancedPositionCorrection", TSF_OBJECT(_pTextService.get()),
                  TSF_VALUE(revision_, "revision"),
                  TraceLoggingPointer(hwnd, "host_hwnd"),
                  TSF_VALUE(hasCaret, "has_caret"),
                  TSF_VALUE(offsetx, "offset_x"),
                  TSF_VALUE(offsety, "offset_y"), TSF_RECT(rc));
      }
    }
    if (IsCurrentFocus() &&
        _pTextService->can_update_composition_position(revision_) &&
        (_pComposition
             ? _pTextService->is_current_composition(_pComposition.get())
             : !_pTextService->is_composing()))
      _pTextService->set_composition_position(rc, _pContext.get(), revision_);
  }
  return S_OK;
}

/* Composition Window Handling */
BOOL tsf_service::update_composition_window(
    wil::com_ptr_nothrow<ITfContext> pContext) {
  const auto revision = candidate_position_revision();
  if (!is_active() || !pContext || !candidate_list_ ||
      !can_update_composition_position(revision))
    return FALSE;
  const auto focus = focus_generation();
  auto candidate = candidate_list_;
  wil::com_ptr_nothrow<ITfContextView> pContextView;
  if (pContext->GetActiveView(pContextView.put()) != S_OK || !pContextView ||
      !is_current_focus_generation(focus) ||
      !can_update_composition_position(revision))
    return FALSE;
  wil::com_ptr_nothrow<CGetTextExtentEditSession> pEditSession;
  pEditSession.attach(new CGetTextExtentEditSession(
      this, pContext, pContextView, active_composition_.current(),
      candidate->style().enhanced_position, revision));
  if (pEditSession == nullptr) {
    return FALSE;
  }
  HRESULT hr = E_FAIL;
  // A read requested from the inline write callback must run after that lock
  // is released, not against the host's pre-write layout.
  const DWORD flags =
      (pending_candidate_.presentation().requires_async_extent(revision)
           ? TF_ES_ASYNC
           : TF_ES_ASYNCDONTCARE) |
      TF_ES_READ;
  TSF_TRACE("TextExtentRequest", TSF_OBJECT(this),
            TraceLoggingPointer(pContext.get(), "context"),
            TSF_VALUE(revision, "revision"), TSF_VALUE(focus, "focus"),
            TSF_VALUE(flags, "flags"));
  const auto request_hr =
      pContext->RequestEditSession(client_id_, pEditSession.get(), flags, &hr);
  TSF_TRACE("TextExtentRequestResult", TSF_OBJECT(this),
            TSF_VALUE(revision, "revision"),
            TSF_VALUE(request_hr, "request_hr"), TSF_VALUE(hr, "session_hr"));
  return SUCCEEDED(request_hr) && SUCCEEDED(hr);
}

void tsf_service::set_composition_position(
    const RECT& rc,
    ITfContext* document,
    tsf_candidate_presentation::revision_type revision) {
  if (!is_active() || !candidate_list_ || !document ||
      !can_update_composition_position(revision) ||
      (pending_candidate_.document() &&
       pending_candidate_.document() != document))
    return;
  const auto focus = focus_generation();
  auto candidate = candidate_list_;
  /* Test if rect is valid.
   * If it is invalid during CUAS test, we need to apply CUAS workaround */
  if (!cuas_workaround_tested_) {
    cuas_workaround_tested_ = TRUE;
    if (rc.top == rc.bottom) {
      cuas_workaround_enabled_ = TRUE;
      return;
    }
  }
  TSF_TRACE("CompositionPosition", TSF_OBJECT(this),
            TraceLoggingPointer(document, "context"),
            TSF_VALUE(revision, "revision"), TSF_VALUE(focus, "focus"),
            TSF_RECT(rc));
  client_.update_input_position(rc);
  if (!is_current_focus_generation(focus) ||
      !can_update_composition_position(revision))
    return;
  candidate->update_input_position(rc);
  if (is_current_focus_generation(focus))
    flush_pending_ui(document, revision);
}

void tsf_service::reset_pending_ui(bool invalidate_focus) {
  TSF_TRACE(
      "PendingUIReset", TSF_OBJECT(this),
      TraceLoggingUInt64(candidate_position_revision(), "revision"),
      TSF_VALUE(pending_candidate_.presentation().pending(), "was_pending"),
      TSF_VALUE(invalidate_focus, "invalidate_focus"),
      TraceLoggingUInt64(focus_generation(), "focus"));
  if (invalidate_focus)
    ++focus_generation_;
  pending_candidate_.reset();
}

bool tsf_service::is_pending_ui_revision(
    ITfContext* document,
    tsf_candidate_presentation::revision_type revision) const {
  return is_active() && pending_candidate_.matches(document, revision);
}

void tsf_service::flush_pending_ui(
    ITfContext* document,
    tsf_candidate_presentation::revision_type revision) {
  if (!is_pending_ui_revision(document, revision) ||
      !pending_candidate_.presentation().may_publish(revision))
    return;
  TSF_TRACE("CandidatePublish", TSF_OBJECT(this),
            TraceLoggingPointer(document, "context"),
            TSF_VALUE(revision, "revision"));
  auto context = pending_candidate_.take_context();
  auto status = pending_candidate_.status();
  reset_pending_ui();
  update_ui(*context, status);
}

/* Inline Preedit */
void tsf_service::prepare_pending_ui(
    TfEditCookie ec,
    wil::com_ptr_nothrow<ITfContext> document,
    tsf_candidate_presentation::revision_type revision,
    bool allow_inline_write) {
  if (!is_pending_ui_revision(document.get(), revision) ||
      !pending_candidate_.presentation().needs_prepare(revision))
    return;
  const bool inline_preedit =
      pending_candidate_.presentation().needs_inline(revision);
  if (inline_preedit && allow_inline_write) {
    const auto context = pending_candidate_.context();
    const auto composition = active_composition_.current();
    const auto lifetime = active_composition_.lifetime();
    const auto focus = focus_generation();
    const auto current = [&] {
      return lifetime && lifetime->active() &&
             is_current_focus_generation(focus) &&
             is_pending_ui_revision(document.get(), revision) &&
             is_current_composition(composition.get());
    };
    // Use the write lock already acquired by HandleResponse or
    // StartComposition. The host may re-enter during a text, attribute or
    // selection update.
    const auto write = [&] {
      if (!current())
        return;
      wil::com_ptr_nothrow<ITfRange> range;
      if (composition->GetRange(range.put()) != S_OK || !range || !current())
        return;
      // Classify before SetText, which may synchronously notify termination.
      if (!lifetime->begin_inline_write())
        return;
      const auto& preedit = context->preedit.str;
      TSF_TRACE("InlinePreeditWriteBegin", TSF_OBJECT(this),
                TraceLoggingPointer(composition.get(), "composition"),
                TraceLoggingPointer(document.get(), "context"),
                TraceLoggingUInt64(composition_generation(), "generation"),
                TSF_VALUE(revision, "revision"),
                TSF_VALUE(preedit.size(), "utf16_units"));
      const auto write_hr = range->SetText(ec, 0, preedit.c_str(),
                                           static_cast<LONG>(preedit.length()));
      TSF_TRACE("InlinePreeditWrite", TSF_OBJECT(this),
                TraceLoggingPointer(composition.get(), "composition"),
                TSF_VALUE(revision, "revision"), TSF_VALUE(write_hr, "hr"),
                TSF_VALUE(preedit.size(), "utf16_units"));
      if (write_hr != S_OK || !current())
        return;
      int sel_cursor = -1;
      for (const auto& attribute : context->preedit.attributes) {
        if (attribute.type == weasel::text_attribute_type::highlighted) {
          sel_cursor = attribute.range.cursor;
          break;
        }
      }
      set_composition_display_attributes(ec, document.get(), range.get());
      if (!current())
        return;
      if (sel_cursor < 0) {
        range->Collapse(ec, TF_ANCHOR_END);
      } else {
        LONG shifted{};
        range->Collapse(ec, TF_ANCHOR_START);
        range->ShiftStart(ec, sel_cursor, &shifted, nullptr);
      }
      TF_SELECTION selection{};
      selection.range = range.get();
      selection.style.ase = TF_AE_NONE;
      selection.style.fInterimChar = FALSE;
      if (current()) {
        [[maybe_unused]] const auto selection_hr =
            document->SetSelection(ec, 1, &selection);
        TSF_TRACE("SetSelection", TSF_OBJECT(this),
                  TSF_VALUE(selection_hr, "hr"));
      }
    };
    write();
    // Do not stall candidate UI forever if a host refuses inline composition.
    // Only this response may release its gate; stale callbacks cannot release
    // a newer response, and the extent read still runs after the write lock.
  }
  if (!is_pending_ui_revision(document.get(), revision) ||
      !pending_candidate_.presentation().finish_prepare(revision))
    return;
  update_composition_window(document);
}

/* Update Composition */
class CInsertTextEditSession : public CEditSession {
 public:
  CInsertTextEditSession(wil::com_ptr_nothrow<tsf_service> pTextService,
                         wil::com_ptr_nothrow<ITfContext> pContext,
                         wil::com_ptr_nothrow<ITfComposition> pComposition,
                         std::shared_ptr<TsfCompositionLifetime> lifetime,
                         const std::wstring& text)
      : CEditSession(pTextService, pContext),
        _text(text),
        _pComposition(std::move(pComposition)),
        lifetime_(std::move(lifetime)) {}

  /* ITfEditSession */
  STDMETHODIMP DoEditSession(TfEditCookie ec);

 private:
  std::wstring _text;
  wil::com_ptr_nothrow<ITfComposition> _pComposition;
  const std::shared_ptr<TsfCompositionLifetime> lifetime_;
};

STDMETHODIMP CInsertTextEditSession::DoEditSession(TfEditCookie ec) {
  wil::com_ptr_nothrow<ITfRange> pRange;
  TF_SELECTION tfSelection;
  HRESULT hRet = S_OK;

  const auto current = [&] {
    return lifetime_ && lifetime_->active() && IsCurrentFocus() &&
           _pTextService->is_current_composition(_pComposition.get());
  };
  if (!current())
    return S_OK;
  if (FAILED(_pComposition->GetRange(pRange.put())) || !pRange)
    return E_FAIL;
  if (!current() || !lifetime_->begin_commit())
    return S_OK;

  TSF_TRACE("CommitWriteBegin", TSF_OBJECT(_pTextService.get()),
            TraceLoggingPointer(_pComposition.get(), "composition"),
            TraceLoggingPointer(_pContext.get(), "context"),
            TSF_VALUE(_text.size(), "utf16_units"));
  const auto write_hr =
      pRange->SetText(ec, 0, _text.c_str(), static_cast<LONG>(_text.length()));
  TSF_TRACE("CommitWriteResult", TSF_OBJECT(_pTextService.get()),
            TraceLoggingPointer(_pComposition.get(), "composition"),
            TraceLoggingPointer(_pContext.get(), "context"),
            TSF_VALUE(write_hr, "hr"), TSF_VALUE(_text.size(), "utf16_units"));
  if (FAILED(write_hr))
    return E_FAIL;
  if (!current())
    return S_OK;

  /* update the selection to an insertion point just past the inserted text. */
  pRange->Collapse(ec, TF_ANCHOR_END);

  tfSelection.range = pRange.get();
  tfSelection.style.ase = TF_AE_NONE;
  tfSelection.style.fInterimChar = FALSE;

  if (!current())
    return S_OK;
  [[maybe_unused]] const auto selection_hr =
      _pContext->SetSelection(ec, 1, &tfSelection);
  TSF_TRACE("SetSelection", TSF_OBJECT(_pTextService.get()),
            TSF_VALUE(selection_hr, "hr"));

  return hRet;
}

BOOL tsf_service::insert_text(wil::com_ptr_nothrow<ITfContext> pContext,
                              const std::wstring& text) {
  if (!is_active() || !pContext)
    return FALSE;
  CInsertTextEditSession* pEditSession;
  HRESULT hr;

  if ((pEditSession = new CInsertTextEditSession(
           this, pContext, active_composition_.current(),
           active_composition_.lifetime(), text)) != NULL) {
    pContext->RequestEditSession(client_id_, pEditSession,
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
    if (!IsCurrentFocus())
      return S_OK;
    return _pTextService->handle_response(ec, _pContext);
  }
};

void tsf_service::update_composition(
    wil::com_ptr_nothrow<ITfContext> pContext) {
  if (!is_active() || !pContext)
    return;
  edit_session_context_ = pContext;
  wil::com_ptr_nothrow<CResponseEditSession> session;
  session.attach(new CResponseEditSession(this, pContext));
  HRESULT hr = E_FAIL;
  const auto generation = activation_generation();
  const auto request = pContext->RequestEditSession(
      client_id_, session.get(), TF_ES_ASYNCDONTCARE | TF_ES_READWRITE, &hr);
  if (is_active_generation(generation))
    async_edit_ = SUCCEEDED(request) && hr == TF_S_ASYNC;
}

/* Composition State */
STDMETHODIMP tsf_service::OnCompositionTerminated(
    TfEditCookie ecWrite,
    ITfComposition* pComposition) {
  TSF_TRACE(
      "OnCompositionTerminated", TSF_OBJECT(this),
      TraceLoggingPointer(pComposition, "terminated"),
      TraceLoggingPointer(active_composition_.current().get(), "current"),
      TraceLoggingUInt64(composition_generation(), "generation"),
      TSF_VALUE(status_.composing, "engine_composing"),
      TraceLoggingBoolean(is_active(), "active"),
      TraceLoggingUInt64(focus_generation(), "focus"),
      TraceLoggingUInt64(candidate_position_revision(), "revision"),
      TSF_VALUE(pending_candidate_.presentation().pending(), "pending_ui"));
  // Normal self-termination and stale callbacks cannot own a newer
  // composition. The host may also terminate a genuine inline composition.
  if (!is_active() || !is_current_composition(pComposition) ||
      !active_composition_.lifetime())
    return S_OK;

  using Termination = TsfCompositionLifetime::Termination;
  const auto decision =
      active_composition_.lifetime()->host_terminated(status_.composing);
  if (decision == Termination::Ignore)
    return S_OK;
  TSF_TRACE("CompositionTerminationDecision", TSF_OBJECT(this),
            TraceLoggingPointer(pComposition, "composition"),
            TraceLoggingUInt64(composition_generation(), "generation"),
            TSF_VALUE(decision == Termination::RetainEngine, "retain_engine"));

  // The host owns this termination. Only the opt-in policy may erase the
  // exact range while the host-provided write cookie is valid; never call
  // EndComposition again or use the current selection as a fallback.
  const wil::com_ptr_nothrow<ITfComposition> keepAlive(pComposition);
  const auto activation = activation_generation();
  const auto focus = focus_generation();
  wil::com_ptr_nothrow<ITfRange> discard_range;
  if (decision == Termination::AbortAndDiscard) {
    [[maybe_unused]] const auto hr = keepAlive->GetRange(discard_range.put());
    if (FAILED(hr))
      discard_range = nullptr;
    TSF_TRACE("ExternalPreeditRange", TSF_OBJECT(this), TSF_VALUE(hr, "hr"));
    if (!is_active_generation(activation) ||
        !is_current_composition(pComposition))
      return S_OK;
  }
  finalize_composition();
  if (decision == Termination::AbortEngine ||
      decision == Termination::AbortAndDiscard) {
    status_.composing = false;
    pending_candidate_.mark_not_composing();
    async_edit_ = FALSE;
    abort_composition(false);
    // Abort invalidates one focus ticket. Refuse the write if a reentrant
    // host event advanced it again or installed another composition.
    if (discard_range && is_active_generation(activation) &&
        !active_composition_.current() &&
        is_current_focus_generation(focus + 1)) {
      [[maybe_unused]] const auto hr =
          discard_range->SetText(ecWrite, 0, L"", 0);
      TSF_TRACE("ExternalPreeditDiscard", TSF_OBJECT(this),
                TSF_VALUE(hr, "hr"));
    }
  }
  return S_OK;
}

void tsf_service::abort_composition(bool clear,
                                    bool notify_engine TSF_TRACE_CALLER_DEF) {
  TSF_TRACE("AbortComposition", TSF_OBJECT(this),
            TraceLoggingUInt64(composition_generation(), "generation"),
            TSF_VALUE(clear, "clear"),
            TSF_VALUE(notify_engine, "notify_engine"),
            TraceLoggingString(caller.function_name(), "caller"),
            TSF_VALUE(caller.line(), "line"));
  if (!is_active() || !candidate_list_)
    return;
  auto candidate = candidate_list_;
  reset_pending_ui(true);
  if (notify_engine) {
    [[maybe_unused]] const auto cleared = client_.clear_composition();
    TSF_TRACE("EngineClearComposition", TSF_OBJECT(this),
              TraceLoggingUInt64(composition_generation(), "generation"),
              TSF_VALUE(cleared, "ok"));
  }
  if (is_composing()) {
    end_composition(edit_session_context_, clear);
  } else {
    // The host may terminate the TSF composition before focus-loss cleanup.
    // End the candidate UI even when the composition pointer is already gone.
    candidate->end_ui();
  }
  committed_ = TRUE;
  candidate->destroy();
}

void tsf_service::finalize_composition() {
  TSF_TRACE(
      "FinalizeComposition", TSF_OBJECT(this),
      TraceLoggingPointer(active_composition_.current().get(), "composition"),
      TraceLoggingUInt64(composition_generation(), "generation"));
  active_composition_.reset();
}

void tsf_service::set_composition(
    wil::com_ptr_nothrow<ITfComposition> pComposition,
    std::shared_ptr<TsfCompositionLifetime> lifetime) {
  // Keep the prior COM reference alive until the new pointer and lifetime
  // are both installed; Release could itself re-enter the service.
  const auto previous =
      active_composition_.replace(std::move(pComposition), std::move(lifetime));
  TSF_DIAGNOSTIC(++composition_generation_;)
  TSF_TRACE(
      "SetComposition", TSF_OBJECT(this),
      TraceLoggingPointer(active_composition_.current().get(), "composition"),
      TraceLoggingUInt64(composition_generation(), "generation"),
      TraceLoggingUInt64(focus_generation(), "focus"));
}

BOOL tsf_service::is_composing() {
  return active_composition_.current() != nullptr;
}

BOOL tsf_service::is_current_composition(ITfComposition* pComposition) {
  return active_composition_.current() != nullptr &&
         active_composition_.current().get() == pComposition;
}
