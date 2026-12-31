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

import weasel.tsf.response_parser;

import std;

STDMETHODIMP tsf_service::DoEditSession(TfEditCookie ec) {
  return handle_response(ec, edit_session_context_);
}

HRESULT tsf_service::handle_response(
    TfEditCookie ec,
    wil::com_ptr_nothrow<ITfContext> document) {
  if (!is_active() || !document || !candidate_list_)
    return S_OK;
  const auto generation = activation_generation();
  const auto focus = focus_generation();
  auto candidate = candidate_list_;
  // get commit string from server
  std::wstring commit;
  weasel::ipc_config config;
  auto context = std::make_shared<weasel::ipc_context>();
  weasel::response_parser parser(&commit, context.get(), &status_, &config,
                                 &candidate->style());

  const bool ok = client_.get_response_data(std::ref(parser));
  TSF_TRACE(
      "EngineResponse", TSF_OBJECT(this),
      TraceLoggingUInt64(composition_generation(), "generation"),
      TraceLoggingPointer(document.get(), "context"),
      TraceLoggingPointer(active_composition_.current().get(), "composition"),
      TSF_VALUE(focus, "focus"), TSF_VALUE(ok, "ok"),
      TSF_VALUE(status_.composing, "composing"),
      TSF_VALUE(!commit.empty(), "has_commit"),
      TSF_VALUE(commit.size(), "commit_utf16_units"),
      TSF_VALUE(context->preedit.str.size(), "preedit_utf16_units"),
      TSF_VALUE(config.inline_preedit, "inline_preedit"));

  update_language_bar(status_);
  if (!is_active_generation(generation) || !is_current_focus_generation(focus))
    return S_OK;

  bool composition_ended = false;
  if (ok && status_.composing) {
    pending_candidate_.begin(context, document, status_, config.inline_preedit);
  } else if (ok) {
    reset_pending_ui();
  }
  if (ok) {
    composition_ended = false;
    if (!commit.empty()) {
      // For auto-selecting, commit and preedit can both exist.
      // Commit the old TSF composition. If Rime immediately has a new
      // preedit (top-word input), _EndComposition() drops the local pointer
      // synchronously, so the following state check starts a new TSF
      // composition instead of observing the old one.
      if (!is_composing()) {
        start_composition(document,
                          cuas_workaround_enabled_ && !config.inline_preedit,
                          tsf_composition_lifetime::purpose::commit);
      }
      if (!is_current_focus_generation(focus))
        return S_OK;
      insert_text(document, commit);
      if (!is_current_focus_generation(focus))
        return S_OK;
      // Keep the candidate UI alive while the replacement composition is
      // being created; otherwise the key-down path destroys the old window
      // and the new one cannot be positioned until key-up.
      end_composition(document, false, !status_.composing);
      if (!is_current_focus_generation(focus))
        return S_OK;
      composition_ended = true;
      committed_ = TRUE;
    } else {
      committed_ = FALSE;
    }
    if (status_.composing && is_current_focus_generation(focus) &&
        pending_candidate_.context() == context) {
      const auto revision = candidate_position_revision();
      if (composition_ended || !is_composing()) {
        // The new composition writes inline preedit under its own write lock,
        // then requests a fresh read-only extent. No empty-range first frame.
        if (!start_composition(
                document, cuas_workaround_enabled_ && !config.inline_preedit,
                config.inline_preedit
                    ? tsf_composition_lifetime::purpose::inline_preedit
                    : tsf_composition_lifetime::purpose::non_inline_placeholder,
                revision, config.discard_preedit_on_external_termination))
          prepare_pending_ui(ec, document, revision, false);
      } else {
        // StartUI is idempotent after a document focus change. Reuse this
        // response's write cookie instead of scheduling another write session.
        candidate->start_ui();
        if (is_current_focus_generation(focus))
          prepare_pending_ui(ec, document, revision);
      }
    } else if (!status_.composing && is_composing()) {
      end_composition(document, true);
    }
  }

  // Wait for the current composition's real text extent before painting new
  // candidates. This avoids one frame at the previous caret position.
  // _IsComposing() can still be false while StartComposition is queued.
  // Publishing here in that case exposes candidates before their anchor.
  if (!status_.composing && is_current_focus_generation(focus)) {
    update_ui(*context, status_);
  }

  return TRUE;
}
