module;
#include "../com/globals.h"
#include <WeaselIPC.h>
#include <WeaselIPCData.h>
#include <windows.h>
#include <msctf.h>
#include <wil/com.h>
#include "../diagnostics/composition_trace.h"

module weasel.tsf;
import :service;
import :candidate;

import weasel.tsf.response_parser;

import std;

STDMETHODIMP WeaselTSF::DoEditSession(TfEditCookie ec) {
  return HandleResponse(ec, _pEditSessionContext);
}

HRESULT WeaselTSF::HandleResponse(TfEditCookie ec,
                                  wil::com_ptr_nothrow<ITfContext> document) {
  if (!IsActive() || !document || !_cand)
    return S_OK;
  const auto generation = ActivationGeneration();
  const auto focus = FocusGeneration();
  auto candidate = _cand;
  // get commit string from server
  std::wstring commit;
  weasel::Config config;
  auto context = std::make_shared<weasel::Context>();
  weasel::ResponseParser parser(&commit, context.get(), &_status, &config,
                                &candidate->style());

  bool ok = m_client.GetResponseData(std::ref(parser));
  TSF_TRACE("EngineResponse", TSF_OBJECT(this),
            TSF_VALUE(CompositionGeneration(), "generation"),
            TraceLoggingPointer(document.get(), "context"),
            TraceLoggingPointer(_pComposition.get(), "composition"),
            TSF_VALUE(focus, "focus"), TSF_VALUE(ok, "ok"),
            TSF_VALUE(_status.composing, "composing"),
            TSF_VALUE(!commit.empty(), "has_commit"),
            TSF_VALUE(commit.size(), "commit_utf16_units"),
            TSF_VALUE(context->preedit.str.size(), "preedit_utf16_units"),
            TSF_VALUE(config.inline_preedit, "inline_preedit"));

  _UpdateLanguageBar(_status);
  if (!IsActiveGeneration(generation) || !IsCurrentFocusGeneration(focus))
    return S_OK;

  bool compositionEnded = false;
  if (ok && _status.composing) {
    _pendingUIContext = context;
    _pendingUIDocument = document;
    _pendingUIStatus = _status;
    _candidatePresentation.begin(config.inline_preedit);
  } else if (ok) {
    _ResetPendingUI();
  }
  if (ok) {
    compositionEnded = false;
    if (!commit.empty()) {
      // For auto-selecting, commit and preedit can both exist.
      // Commit the old TSF composition. If Rime immediately has a new
      // preedit (top-word input), _EndComposition() drops the local pointer
      // synchronously, so the following state check starts a new TSF
      // composition instead of observing the old one.
      if (!_IsComposing()) {
        _StartComposition(document,
                          _fCUASWorkaroundEnabled && !config.inline_preedit,
                          TsfCompositionLifetime::Purpose::Commit);
      }
      if (!IsCurrentFocusGeneration(focus))
        return S_OK;
      _InsertText(document, commit);
      if (!IsCurrentFocusGeneration(focus))
        return S_OK;
      // Keep the candidate UI alive while the replacement composition is
      // being created; otherwise the key-down path destroys the old window
      // and the new one cannot be positioned until key-up.
      _EndComposition(document, false, !_status.composing);
      if (!IsCurrentFocusGeneration(focus))
        return S_OK;
      compositionEnded = true;
      _committed = TRUE;
    } else {
      _committed = FALSE;
    }
    if (_status.composing && IsCurrentFocusGeneration(focus) &&
        _pendingUIContext == context) {
      const auto revision = _CandidatePositionRevision();
      if (compositionEnded || !_IsComposing()) {
        // The new composition writes inline preedit under its own write lock,
        // then requests a fresh read-only extent. No empty-range first frame.
        if (!_StartComposition(
                document, _fCUASWorkaroundEnabled && !config.inline_preedit,
                config.inline_preedit
                    ? TsfCompositionLifetime::Purpose::InlinePreedit
                    : TsfCompositionLifetime::Purpose::NonInlinePlaceholder,
                revision, config.discard_preedit_on_external_termination))
          _PreparePendingUI(ec, document, revision, false);
      } else {
        // StartUI is idempotent after a document focus change. Reuse this
        // response's write cookie instead of scheduling another write session.
        candidate->StartUI();
        if (IsCurrentFocusGeneration(focus))
          _PreparePendingUI(ec, document, revision);
      }
    } else if (!_status.composing && _IsComposing()) {
      _EndComposition(document, true);
    }
  }

  // Wait for the current composition's real text extent before painting new
  // candidates. This avoids one frame at the previous caret position.
  // _IsComposing() can still be false while StartComposition is queued.
  // Publishing here in that case exposes candidates before their anchor.
  if (!_status.composing && IsCurrentFocusGeneration(focus)) {
    _UpdateUI(*context, _status);
  }

  return TRUE;
}
