#include <windows.h>
#include <msctf.h>
#include <wil/com.h>
#include "WeaselTSF.h"
#include "CandidateList.h"
#include "ResponseParser.h"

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

  _UpdateLanguageBar(_status);
  if (!IsActiveGeneration(generation) || !IsCurrentFocusGeneration(focus))
    return S_OK;

  bool compositionEnded = false;
  if (ok && _status.composing) {
    _pendingUIContext = context;
    _pendingUIDocument = document;
    _pendingUIStatus = _status;
    _hasPendingUI = true;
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
                          _fCUASWorkaroundEnabled && !config.inline_preedit);
      }
      _InsertText(document, commit);
      // Keep the candidate UI alive while the replacement composition is
      // being created; otherwise the key-down path destroys the old window
      // and the new one cannot be positioned until key-up.
      _EndComposition(document, false, !_status.composing);
      compositionEnded = true;
      _committed = TRUE;
    } else {
      _committed = FALSE;
    }
    if (_status.composing && (compositionEnded || !_IsComposing())) {
      _StartComposition(document,
                        _fCUASWorkaroundEnabled && !config.inline_preedit);
    } else if (!_status.composing && _IsComposing()) {
      _EndComposition(document, true);
    }
    if (_IsComposing() && config.inline_preedit) {
      _ShowInlinePreedit(document, context);
    }
  }

  // For a normal update, position the panel before publishing new candidates.
  // After a commit, the replacement composition's extent session flushes the
  // pending UI from _SetCompositionPosition().
  if (ok && _status.composing && !compositionEnded &&
      IsCurrentFocusGeneration(focus)) {
    // StartUI is idempotent. A document focus change may have retired
    // the old HWND even if the host has not ended its composition yet.
    candidate->StartUI();
    if (IsCurrentFocusGeneration(focus))
      _UpdateCompositionWindow(document);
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
