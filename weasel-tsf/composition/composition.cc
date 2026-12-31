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
class start_composition_edit_session : public tsf_edit_session {
 public:
  start_composition_edit_session(
      wil::com_ptr_nothrow<tsf_service> service,
      wil::com_ptr_nothrow<ITfContext> document,
      BOOL enable_cuas_workaround,
      tsf_composition_lifetime::purpose purpose,
      std::optional<tsf_candidate_presentation::revision_type> pending_revision,
      bool discard_external)
      : tsf_edit_session(service, document),
        cuas_workaround_enabled_(enable_cuas_workaround),
        lifetime_(std::make_shared<tsf_composition_lifetime>(purpose,
                                                             discard_external)),
        pending_revision_(pending_revision) {}

  /* ITfEditSession */
  STDMETHODIMP DoEditSession(TfEditCookie ec) override;

 private:
  BOOL cuas_workaround_enabled_;
  std::shared_ptr<tsf_composition_lifetime> lifetime_;
  std::optional<tsf_candidate_presentation::revision_type> pending_revision_;
};

STDMETHODIMP start_composition_edit_session::DoEditSession(TfEditCookie ec) {
  const auto& service = text_service();
  const auto& document = context();
  if (!is_current_focus() ||
      (pending_revision_ &&
       !service->is_pending_ui_revision(document.get(), *pending_revision_)))
    return S_OK;
  const auto create = [&]() -> HRESULT {
    wil::com_ptr_nothrow<ITfInsertAtSelection> insert;
    wil::com_ptr_nothrow<ITfRange> range;
    if (document->QueryInterface(IID_ITfInsertAtSelection, insert.put_void()) !=
            S_OK ||
        insert->InsertTextAtSelection(ec, TF_IAS_QUERYONLY, nullptr, 0,
                                      range.put()) != S_OK ||
        !range)
      return E_FAIL;

    wil::com_ptr_nothrow<ITfContextComposition> context_composition;
    wil::com_ptr_nothrow<ITfComposition> composition;
    if (document->QueryInterface(IID_ITfContextComposition,
                                 context_composition.put_void()) != S_OK ||
        context_composition->StartComposition(ec, range.get(), service.get(),
                                              composition.put()) != S_OK ||
        !composition)
      return E_FAIL;
    if (!is_current_focus() ||
        (pending_revision_ && !service->is_pending_ui_revision(
                                  document.get(), *pending_revision_))) {
      composition->EndComposition(ec);
      return S_OK;
    }
    service->set_composition(composition, lifetime_);
    TF_SELECTION selection{};
    range->Collapse(ec, TF_ANCHOR_END);
    selection.range = range.get();
    selection.style.ase = TF_AE_NONE;
    selection.style.fInterimChar = FALSE;
    [[maybe_unused]] const auto selection_hr =
        document->SetSelection(ec, 1, &selection);
    TSF_TRACE("SetSelection", TSF_OBJECT(service.get()),
              TSF_VALUE(selection_hr, "hr"));
    return S_OK;
  };
  const auto result = create();
  TSF_TRACE("CompositionStartResult", TSF_OBJECT(service.get()),
            TraceLoggingPointer(document.get(), "context"),
            TSF_VALUE(service->composition_generation(), "generation"),
            TSF_VALUE(pending_revision_.value_or(0), "revision"),
            TSF_VALUE(pending_revision_.has_value(), "for_preedit"),
            TSF_VALUE(result, "hr"));

  // Temporary compositions used only to commit text must not publish the
  // next composition's candidate frame. A real start has the response ticket.
  // If a host refuses the start, retain the selection-extent fallback.
  if (pending_revision_ && is_current_focus())
    service->prepare_pending_ui(ec, document, *pending_revision_,
                                SUCCEEDED(result));
  return result;
}

bool tsf_service::start_composition(
    wil::com_ptr_nothrow<ITfContext> document,
    BOOL enable_cuas_workaround,
    tsf_composition_lifetime::purpose purpose,
    std::optional<tsf_candidate_presentation::revision_type> pending_revision,
    bool discard_external) {
  if (!is_active() || !document || !candidate_list_)
    return false;
  auto candidate = candidate_list_;
  const auto generation = activation_generation();
  const auto focus = focus_generation();
  wil::com_ptr_nothrow<start_composition_edit_session> session;
  // Adopt the COM object's initial reference.
  // NOLINTNEXTLINE(cppcoreguidelines-owning-memory)
  session.attach(new start_composition_edit_session(
      this, document, enable_cuas_workaround, purpose, pending_revision,
      discard_external));
  candidate->start_ui();
  if (!session || !is_active_generation(generation) ||
      !is_current_focus_generation(focus))
    return false;
  HRESULT hr = E_FAIL;
  const auto requested = document->RequestEditSession(
      client_id_, session.get(), TF_ES_ASYNCDONTCARE | TF_ES_READWRITE, &hr);
  TSF_TRACE("CompositionStartRequested", TSF_OBJECT(this),
            TraceLoggingPointer(document.get(), "context"),
            TSF_VALUE(focus, "focus"),
            TSF_VALUE(pending_revision.value_or(0), "revision"),
            TSF_VALUE(pending_revision.has_value(), "for_preedit"),
            TSF_VALUE(requested, "request_hr"), TSF_VALUE(hr, "session_hr"));
  return SUCCEEDED(requested) && SUCCEEDED(hr);
}

/* End Composition */
class end_composition_edit_session : public tsf_edit_session {
 public:
  end_composition_edit_session(
      wil::com_ptr_nothrow<tsf_service> service,
      wil::com_ptr_nothrow<ITfContext> document,
      wil::com_ptr_nothrow<ITfComposition> composition,
      std::shared_ptr<tsf_composition_lifetime> lifetime,
      BOOL clear = TRUE)
      : tsf_edit_session(service, document),
        composition_(std::move(composition)),
        lifetime_(std::move(lifetime)),
        clear_(clear) {}

  /* ITfEditSession */
  STDMETHODIMP DoEditSession(TfEditCookie ec) override;

 private:
  wil::com_ptr_nothrow<ITfComposition> composition_;
  std::shared_ptr<tsf_composition_lifetime> lifetime_;
  BOOL clear_;
};

STDMETHODIMP end_composition_edit_session::DoEditSession(TfEditCookie ec) {
  const auto& service = text_service();
  const auto& document = context();
  TSF_TRACE("EndEditSession", TSF_OBJECT(service.get()),
            TraceLoggingPointer(composition_.get(), "composition"),
            TSF_VALUE(clear_, "clear"));
  /* Clear the dummy text we set before, if any. */
  if (composition_ == nullptr)
    return S_OK;
  // Avoid null pointer dereference
  if (!service || !document || !lifetime_ || !lifetime_->begin_end())
    return S_OK;

  // Use the captured old composition, not the service's potentially newer
  // composition (or its cleared pointer after Deactivate).
  service->clear_composition_display_attributes(ec, document.get(),
                                                composition_.get());
  if (lifetime_->ended())
    return S_OK;

  wil::com_ptr_nothrow<ITfRange> composition_range;
  if (clear_ && composition_->GetRange(composition_range.put()) == S_OK &&
      !lifetime_->ended() && composition_range) {
    [[maybe_unused]] const auto hr = composition_range->SetText(ec, 0, L"", 0);
    TSF_TRACE("ClearCompositionText", TSF_OBJECT(service.get()),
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
  if (service->is_current_composition(composition_.get()))
    service->finalize_composition();
  [[maybe_unused]] const auto end_hr = composition_->EndComposition(ec);
  TSF_TRACE("EndCompositionResult", TSF_OBJECT(service.get()),
            TraceLoggingPointer(composition_.get(), "composition"),
            TSF_VALUE(end_hr, "hr"));
  return S_OK;
}

void tsf_service::end_composition(wil::com_ptr_nothrow<ITfContext> document,
                                  BOOL clear,
                                  BOOL end_ui TSF_TRACE_CALLER_DEF) {
  TSF_TRACE(
      "EndComposition", TSF_OBJECT(this),
      TraceLoggingPointer(active_composition_.current().get(), "composition"),
      TraceLoggingUInt64(composition_generation(), "generation"),
      TSF_VALUE(clear, "clear"), TSF_VALUE(end_ui, "end_ui"),
      TraceLoggingString(caller.function_name(), "caller"),
      TSF_VALUE(caller.line(), "line"));
  auto composition = active_composition_.current();
  auto lifetime = active_composition_.lifetime();
  auto candidate = candidate_list_;
  const auto generation = activation_generation();
  const auto client = client_id_;
  const bool teardown = deactivating_;
  if (end_ui && candidate)
    candidate->end_ui();
  if (!document || !composition || !lifetime || !lifetime->active() ||
      client == TF_CLIENTID_NULL ||
      (!teardown && !is_active_generation(generation)))
    return;
  wil::com_ptr_nothrow<end_composition_edit_session> edit;
  // Adopt the COM object's initial reference.
  // NOLINTNEXTLINE(cppcoreguidelines-owning-memory)
  edit.attach(new (std::nothrow) end_composition_edit_session(
      this, document, composition, lifetime, clear));
  if (edit) {
    HRESULT hr = E_FAIL;
    [[maybe_unused]] const auto request = document->RequestEditSession(
        client, edit.get(), TF_ES_ASYNCDONTCARE | TF_ES_READWRITE, &hr);
    TSF_TRACE("EndCompositionRequested", TSF_OBJECT(this),
              TraceLoggingPointer(composition.get(), "composition"),
              TSF_VALUE(request, "request_hr"), TSF_VALUE(hr, "session_hr"));
  }
}

/* Get Text Extent */
class get_text_extent_edit_session : public tsf_edit_session {
 public:
  get_text_extent_edit_session(
      wil::com_ptr_nothrow<tsf_service> service,
      wil::com_ptr_nothrow<ITfContext> document,
      wil::com_ptr_nothrow<ITfContextView> context_view,
      wil::com_ptr_nothrow<ITfComposition> composition,
      bool enhanced_position,
      tsf_candidate_presentation::revision_type revision)
      : tsf_edit_session(service, document),
        context_view_(context_view),
        composition_(composition),
        enhanced_position_(enhanced_position),
        revision_(revision) {}

  /* ITfEditSession */
  STDMETHODIMP DoEditSession(TfEditCookie ec) override;

 private:
  wil::com_ptr_nothrow<ITfContextView> context_view_;
  wil::com_ptr_nothrow<ITfComposition> composition_;
  bool enhanced_position_;
  tsf_candidate_presentation::revision_type revision_;
};

STDMETHODIMP get_text_extent_edit_session::DoEditSession(TfEditCookie ec) {
  const auto& service = text_service();
  const auto& document = context();
  if (!is_current_focus() ||
      !service->can_update_composition_position(revision_) ||
      (composition_ && !service->is_current_composition(composition_.get())) ||
      (!composition_ && service->is_composing()))
    return S_OK;
  wil::com_ptr_nothrow<ITfInsertAtSelection> insert_at_selection;
  wil::com_ptr_nothrow<ITfRange> range;
  RECT rc{};
  BOOL clipped = FALSE;
  TF_SELECTION selection{};
  ULONG selection_count = 0;

  if (FAILED(document->QueryInterface(IID_ITfInsertAtSelection,
                                      insert_at_selection.put_void())))
    return E_FAIL;
  if (FAILED(document->GetSelection(ec, TF_DEFAULT_SELECTION, 1, &selection,
                                    &selection_count)))
    return E_FAIL;

  wil::com_ptr_nothrow<ITfRange> selection_range;
  selection_range.attach(selection.range);
  if (composition_ != nullptr && composition_->GetRange(range.put()) == S_OK &&
      range) {
    wil::com_ptr_nothrow<ITfContext> range_context;
    if (range->GetContext(range_context.put()) != S_OK ||
        range_context.get() != document.get()) {
      // A composition can outlive a document focus transition. Never pass
      // its old range into the newly focused context's view.
      range.reset();
    } else {
      range->Collapse(ec, TF_ANCHOR_START);
    }
  }
  if (!range) {
    // A selection in this context is a valid fallback before composition
    // creation or after the old composition has ended.
    if (selection_count != 1)
      return S_OK;
    range = std::move(selection_range);
  }

  const auto extent_hr =
      range ? context_view_->GetTextExt(ec, range.get(), &rc, &clipped)
            : E_FAIL;
  TSF_TRACE("TextExtent", TSF_OBJECT(service.get()),
            TraceLoggingPointer(document.get(), "context"),
            TraceLoggingPointer(composition_.get(), "composition"),
            TraceLoggingPointer(context_view_.get(), "view"),
            TSF_VALUE(revision_, "revision"), TSF_VALUE(extent_hr, "hr"),
            TSF_VALUE(clipped, "clipped"), TSF_RECT(rc));
  if (range && extent_hr == S_OK &&
      (rc.left != 0 || rc.top != 0 || rc.right != 0 || rc.bottom != 0) &&
      rc.left <= rc.right && rc.top <= rc.bottom) {
    // get the foreground window pos and check if rc from GetTextExt is out of
    // window
    if (enhanced_position_) {
      HWND hwnd = nullptr;
      RECT foreground_rect{};
      // Prefer the active TSF view, not an unrelated foreground HWND from
      // a window switch while this asynchronous edit session was queued.
      if (SUCCEEDED(context_view_->GetWnd(&hwnd)) && hwnd)
        hwnd = GetAncestor(hwnd, GA_ROOT);
      if (!hwnd)
        hwnd = GetForegroundWindow();
      if (hwnd && ::GetWindowRect(hwnd, &foreground_rect) &&
          (rc.left < foreground_rect.left || rc.left > foreground_rect.right ||
           rc.top < foreground_rect.top || rc.top > foreground_rect.bottom)) {
        POINT pt{};
        const bool has_caret = ::GetCaretPos(&pt);
        const auto offset_x =
            foreground_rect.left - rc.left + (has_caret ? pt.x : 0);
        const auto offset_y =
            foreground_rect.top - rc.top + (has_caret ? pt.y : 0);
        rc.left += offset_x;
        rc.right += offset_x;
        rc.top += offset_y;
        rc.bottom += offset_y;
        TSF_TRACE("EnhancedPositionCorrection", TSF_OBJECT(service.get()),
                  TSF_VALUE(revision_, "revision"),
                  TraceLoggingPointer(hwnd, "host_hwnd"),
                  TSF_VALUE(has_caret, "has_caret"),
                  TSF_VALUE(offset_x, "offset_x"),
                  TSF_VALUE(offset_y, "offset_y"), TSF_RECT(rc));
      }
    }
    if (is_current_focus() &&
        service->can_update_composition_position(revision_) &&
        (composition_ ? service->is_current_composition(composition_.get())
                      : !service->is_composing()))
      service->set_composition_position(rc, document.get(), revision_);
  }
  return S_OK;
}

/* Composition Window Handling */
BOOL tsf_service::update_composition_window(
    wil::com_ptr_nothrow<ITfContext> document) {
  const auto revision = candidate_position_revision();
  if (!is_active() || !document || !candidate_list_ ||
      !can_update_composition_position(revision))
    return FALSE;
  const auto focus = focus_generation();
  auto candidate = candidate_list_;
  wil::com_ptr_nothrow<ITfContextView> context_view;
  if (document->GetActiveView(context_view.put()) != S_OK || !context_view ||
      !is_current_focus_generation(focus) ||
      !can_update_composition_position(revision))
    return FALSE;
  wil::com_ptr_nothrow<get_text_extent_edit_session> edit;
  // Adopt the COM object's initial reference.
  // NOLINTNEXTLINE(cppcoreguidelines-owning-memory)
  edit.attach(new get_text_extent_edit_session(
      this, document, context_view, active_composition_.current(),
      candidate->style().enhanced_position, revision));
  if (edit == nullptr) {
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
            TraceLoggingPointer(document.get(), "context"),
            TSF_VALUE(revision, "revision"), TSF_VALUE(focus, "focus"),
            TSF_VALUE(flags, "flags"));
  const auto request_hr =
      document->RequestEditSession(client_id_, edit.get(), flags, &hr);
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
class insert_text_edit_session : public tsf_edit_session {
 public:
  insert_text_edit_session(wil::com_ptr_nothrow<tsf_service> service,
                           wil::com_ptr_nothrow<ITfContext> document,
                           wil::com_ptr_nothrow<ITfComposition> composition,
                           std::shared_ptr<tsf_composition_lifetime> lifetime,
                           const std::wstring& text)
      : tsf_edit_session(service, document),
        text_(text),
        composition_(std::move(composition)),
        lifetime_(std::move(lifetime)) {}

  /* ITfEditSession */
  STDMETHODIMP DoEditSession(TfEditCookie ec) override;

 private:
  std::wstring text_;
  wil::com_ptr_nothrow<ITfComposition> composition_;
  std::shared_ptr<tsf_composition_lifetime> lifetime_;
};

STDMETHODIMP insert_text_edit_session::DoEditSession(TfEditCookie ec) {
  const auto& service = text_service();
  const auto& document = context();
  wil::com_ptr_nothrow<ITfRange> range;
  TF_SELECTION selection{};

  const auto current = [&] {
    return lifetime_ && lifetime_->active() && is_current_focus() &&
           service->is_current_composition(composition_.get());
  };
  if (!current())
    return S_OK;
  if (FAILED(composition_->GetRange(range.put())) || !range)
    return E_FAIL;
  if (!current() || !lifetime_->begin_commit())
    return S_OK;

  TSF_TRACE("CommitWriteBegin", TSF_OBJECT(service.get()),
            TraceLoggingPointer(composition_.get(), "composition"),
            TraceLoggingPointer(document.get(), "context"),
            TSF_VALUE(text_.size(), "utf16_units"));
  const auto write_hr =
      range->SetText(ec, 0, text_.c_str(), static_cast<LONG>(text_.length()));
  TSF_TRACE("CommitWriteResult", TSF_OBJECT(service.get()),
            TraceLoggingPointer(composition_.get(), "composition"),
            TraceLoggingPointer(document.get(), "context"),
            TSF_VALUE(write_hr, "hr"), TSF_VALUE(text_.size(), "utf16_units"));
  if (FAILED(write_hr))
    return E_FAIL;
  if (!current())
    return S_OK;

  /* update the selection to an insertion point just past the inserted text. */
  range->Collapse(ec, TF_ANCHOR_END);

  selection.range = range.get();
  selection.style.ase = TF_AE_NONE;
  selection.style.fInterimChar = FALSE;

  if (!current())
    return S_OK;
  [[maybe_unused]] const auto selection_hr =
      document->SetSelection(ec, 1, &selection);
  TSF_TRACE("SetSelection", TSF_OBJECT(service.get()),
            TSF_VALUE(selection_hr, "hr"));

  return S_OK;
}

BOOL tsf_service::insert_text(wil::com_ptr_nothrow<ITfContext> document,
                              const std::wstring& text) {
  if (!is_active() || !document)
    return FALSE;
  wil::com_ptr_nothrow<insert_text_edit_session> edit;
  // Adopt the COM object's initial reference.
  // NOLINTNEXTLINE(cppcoreguidelines-owning-memory)
  edit.attach(new insert_text_edit_session(
      this, document, active_composition_.current(),
      active_composition_.lifetime(), text));
  if (edit) {
    HRESULT hr = E_FAIL;
    document->RequestEditSession(client_id_, edit.get(),
                                 TF_ES_ASYNCDONTCARE | TF_ES_READWRITE, &hr);
  }

  return TRUE;
}

// A TSF asynchronous request can outlive its activation or be delivered after
// another context became current. Capture both instead of submitting the
// mutable service object itself as the edit session.
class response_edit_session : public tsf_edit_session {
 public:
  using tsf_edit_session::tsf_edit_session;
  STDMETHODIMP DoEditSession(TfEditCookie ec) override {
    if (!is_current_focus())
      return S_OK;
    return text_service()->handle_response(ec, context());
  }
};

void tsf_service::update_composition(
    wil::com_ptr_nothrow<ITfContext> document) {
  if (!is_active() || !document)
    return;
  edit_session_context_ = document;
  wil::com_ptr_nothrow<response_edit_session> session;
  // Adopt the COM object's initial reference.
  // NOLINTNEXTLINE(cppcoreguidelines-owning-memory)
  session.attach(new response_edit_session(this, document));
  HRESULT hr = E_FAIL;
  const auto generation = activation_generation();
  const auto request = document->RequestEditSession(
      client_id_, session.get(), TF_ES_ASYNCDONTCARE | TF_ES_READWRITE, &hr);
  if (is_active_generation(generation))
    async_edit_ = SUCCEEDED(request) && hr == TF_S_ASYNC;
}

/* Composition State */
STDMETHODIMP tsf_service::OnCompositionTerminated(TfEditCookie write_cookie,
                                                  ITfComposition* composition) {
  TSF_TRACE(
      "OnCompositionTerminated", TSF_OBJECT(this),
      TraceLoggingPointer(composition, "terminated"),
      TraceLoggingPointer(active_composition_.current().get(), "current"),
      TraceLoggingUInt64(composition_generation(), "generation"),
      TSF_VALUE(status_.composing, "engine_composing"),
      TraceLoggingBoolean(is_active(), "active"),
      TraceLoggingUInt64(focus_generation(), "focus"),
      TraceLoggingUInt64(candidate_position_revision(), "revision"),
      TSF_VALUE(pending_candidate_.presentation().pending(), "pending_ui"));
  // Normal self-termination and stale callbacks cannot own a newer
  // composition. The host may also terminate a genuine inline composition.
  if (!is_active() || !is_current_composition(composition) ||
      !active_composition_.lifetime())
    return S_OK;

  using termination = tsf_composition_lifetime::termination;
  const auto decision =
      active_composition_.lifetime()->host_terminated(status_.composing);
  if (decision == termination::ignore)
    return S_OK;
  TSF_TRACE("CompositionTerminationDecision", TSF_OBJECT(this),
            TraceLoggingPointer(composition, "composition"),
            TraceLoggingUInt64(composition_generation(), "generation"),
            TSF_VALUE(decision == termination::retain_engine, "retain_engine"));

  // The host owns this termination. Only the opt-in policy may erase the
  // exact range while the host-provided write cookie is valid; never call
  // EndComposition again or use the current selection as a fallback.
  const wil::com_ptr_nothrow<ITfComposition> keep_alive(composition);
  const auto activation = activation_generation();
  const auto focus = focus_generation();
  wil::com_ptr_nothrow<ITfRange> discard_range;
  if (decision == termination::abort_and_discard) {
    [[maybe_unused]] const auto hr = keep_alive->GetRange(discard_range.put());
    if (FAILED(hr))
      discard_range = nullptr;
    TSF_TRACE("ExternalPreeditRange", TSF_OBJECT(this), TSF_VALUE(hr, "hr"));
    if (!is_active_generation(activation) ||
        !is_current_composition(composition))
      return S_OK;
  }
  finalize_composition();
  if (decision == termination::abort_engine ||
      decision == termination::abort_and_discard) {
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
          discard_range->SetText(write_cookie, 0, L"", 0);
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
    wil::com_ptr_nothrow<ITfComposition> composition,
    std::shared_ptr<tsf_composition_lifetime> lifetime) {
  // Keep the prior COM reference alive until the new pointer and lifetime
  // are both installed; Release could itself re-enter the service.
  const auto previous =
      active_composition_.replace(std::move(composition), std::move(lifetime));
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

BOOL tsf_service::is_current_composition(ITfComposition* composition) {
  return active_composition_.current() != nullptr &&
         active_composition_.current().get() == composition;
}
