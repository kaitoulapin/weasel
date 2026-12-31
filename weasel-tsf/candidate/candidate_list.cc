module;
#include "../com/globals.h"
#include <ipc/model.h>
#include <windows.h>
#include <msctf.h>
#include <ctffunc.h>
#include <wil/com.h>
#include <cassert>
#include <oleauto.h>
#include "../diagnostics/composition_trace.h"
#include <ipc/key_event.h>
#include <math.h>
#include <wil/resource.h>

module weasel.tsf;
import weasel.tsf.key_translation;
import weasel.tsf.ui;
import weasel.tsf.ipc_client;
import :service;
import :candidate;

import std;
import weasel.localization;

using namespace std;
using namespace weasel;

CCandidateList::CCandidateList(WeaselTSF* pTextService)
    : _ui(make_unique<candidate_ui>()), _tsf(pTextService), _pbShow(TRUE) {
  _cRef = 1;
  _localized_description =
      native_text(native_ui_language(), native_message::candidate_list);
}

CCandidateList::~CCandidateList() {}

STDMETHODIMP CCandidateList::QueryInterface(REFIID riid, void** ppvObj) {
  if (ppvObj == nullptr) {
    return E_INVALIDARG;
  }

  *ppvObj = nullptr;

  if (IsEqualIID(riid, IID_ITfUIElement) ||
      IsEqualIID(riid, IID_ITfCandidateListUIElement) ||
      IsEqualIID(riid, IID_ITfCandidateListUIElementBehavior)) {
    *ppvObj = (ITfCandidateListUIElementBehavior*)this;
  } else if (IsEqualIID(riid, IID_IUnknown) ||
             IsEqualIID(riid,
                        __uuidof(ITfIntegratableCandidateListUIElement))) {
    *ppvObj = (ITfIntegratableCandidateListUIElement*)this;
  }

  if (*ppvObj) {
    AddRef();
    return S_OK;
  }

  return E_NOINTERFACE;
}

STDMETHODIMP_(ULONG) CCandidateList::AddRef(void) {
  return ++_cRef;
}

STDMETHODIMP_(ULONG) CCandidateList::Release(void) {
  LONG cr = --_cRef;

  assert(_cRef >= 0);

  if (_cRef == 0) {
    delete this;
  }

  return cr;
}

STDMETHODIMP CCandidateList::GetDescription(BSTR* pbstr) {
  if (!pbstr)
    return E_INVALIDARG;
  // The COM caller owns the BSTR. Only the source string is shared.
  *pbstr = SysAllocString(_localized_description);
  return *pbstr ? S_OK : E_OUTOFMEMORY;
}

STDMETHODIMP CCandidateList::GetGUID(GUID* pguid) {
  /// 36c3c795-7159-45aa-ab12-30229a51dbd3
  *pguid = {0x36c3c795,
            0x7159,
            0x45aa,
            {0xab, 0x12, 0x30, 0x22, 0x9a, 0x51, 0xdb, 0xd3}};
  return S_OK;
}

#ifdef WEASEL_TSF_DIAGNOSTICS
namespace {
void trace_candidate_bounds(WeaselTSF* tsf,
                            weasel::candidate_ui& ui,
                            const char* phase) {
  if (!TSF_TRACE_ENABLED())
    return;
  const auto hwnd = ui.hwnd();
  RECT bounds{};
  const BOOL valid = hwnd && GetWindowRect(hwnd, &bounds);
  TSF_TRACE(
      "CandidateBounds", TSF_OBJECT(tsf), TraceLoggingPointer(hwnd, "hwnd"),
      TraceLoggingString(phase, "phase"),
      TSF_VALUE(tsf ? tsf->_CandidatePositionRevision() : 0, "revision"),
      TSF_VALUE(valid, "valid"),
      TSF_VALUE(hwnd && IsWindowVisible(hwnd), "visible"), TSF_RECT(bounds));
}
}  // namespace
#endif

STDMETHODIMP CCandidateList::Show(BOOL showCandidateWindow) {
  TSF_TRACE("CandidateShow", TSF_OBJECT(_tsf),
            TSF_VALUE(showCandidateWindow, "show"));
  if (showCandidateWindow && _tsf)
    _ui->Show();
  else
    _ui->Hide();
  TSF_DIAGNOSTIC(trace_candidate_bounds(_tsf, *_ui, "show");)
  return S_OK;
}

STDMETHODIMP CCandidateList::IsShown(BOOL* pIsShow) {
  *pIsShow = _ui->IsShown();
  return S_OK;
}

STDMETHODIMP CCandidateList::GetUpdatedFlags(DWORD* pdwFlags) {
  if (!pdwFlags)
    return E_INVALIDARG;

  *pdwFlags = TF_CLUIE_DOCUMENTMGR | TF_CLUIE_COUNT | TF_CLUIE_SELECTION |
              TF_CLUIE_STRING | TF_CLUIE_CURRENTPAGE;
  return S_OK;
}

STDMETHODIMP CCandidateList::GetDocumentMgr(ITfDocumentMgr** ppdim) {
  if (!ppdim)
    return E_POINTER;
  *ppdim = nullptr;
  auto pThreadMgr = _tsf ? _tsf->_GetThreadMgr() : nullptr;
  if (pThreadMgr == nullptr) {
    return E_FAIL;
  }
  if (FAILED(pThreadMgr->GetFocus(ppdim)) || (*ppdim == nullptr)) {
    return E_FAIL;
  }
  return S_OK;
}

STDMETHODIMP CCandidateList::GetCount(UINT* pCandidateCount) {
  *pCandidateCount = static_cast<UINT>(_ui->ctx().cinfo.candies.size());
  return S_OK;
}

STDMETHODIMP CCandidateList::GetSelection(UINT* pSelectedCandidateIndex) {
  *pSelectedCandidateIndex = _ui->ctx().cinfo.highlighted;
  return S_OK;
}

STDMETHODIMP CCandidateList::GetString(UINT uIndex, BSTR* pbstr) {
  *pbstr = nullptr;
  auto& cinfo = _ui->ctx().cinfo;
  if (uIndex >= cinfo.candies.size())
    return E_INVALIDARG;

  auto& str = cinfo.candies[uIndex].str;
  *pbstr = SysAllocStringLen(str.c_str(), static_cast<UINT>(str.size()) + 1);

  return S_OK;
}

STDMETHODIMP CCandidateList::GetPageIndex(UINT* pIndex,
                                          UINT uSize,
                                          UINT* puPageCnt) {
  if (!puPageCnt)
    return E_INVALIDARG;
  *puPageCnt = 1;
  if (pIndex) {
    if (uSize < *puPageCnt) {
      return E_INVALIDARG;
    }
    *pIndex = 0;
  }
  return S_OK;
}

STDMETHODIMP CCandidateList::SetPageIndex(UINT* pIndex, UINT uPageCnt) {
  if (!pIndex)
    return E_INVALIDARG;
  return S_OK;
}

STDMETHODIMP CCandidateList::GetCurrentPage(UINT* puPage) {
  *puPage = 0;
  return S_OK;
}

STDMETHODIMP CCandidateList::SetSelection(UINT nIndex) {
  _ui->ctx().cinfo.highlighted = nIndex;
  return S_OK;
}

STDMETHODIMP CCandidateList::Finalize(void) {
  Destroy();
  return S_OK;
}

STDMETHODIMP CCandidateList::Abort(void) {
  if (_tsf && _tsf->IsActive()) {
    const wil::com_ptr_nothrow<WeaselTSF> owner(_tsf);
    owner->_AbortComposition(true);
  }
  Destroy();
  return S_OK;
}

STDMETHODIMP CCandidateList::SetIntegrationStyle(GUID guidIntegrationStyle) {
  return S_OK;
}

STDMETHODIMP CCandidateList::GetSelectionStyle(
    TfIntegratableCandidateListSelectionStyle* ptfSelectionStyle) {
  *ptfSelectionStyle = _selectionStyle;
  return S_OK;
}

STDMETHODIMP CCandidateList::OnKeyDown(WPARAM wParam,
                                       LPARAM lParam,
                                       BOOL* pIsEaten) {
  *pIsEaten = _tsf && _tsf->IsActive();
  return S_OK;
}

STDMETHODIMP CCandidateList::ShowCandidateNumbers(BOOL* pIsShow) {
  *pIsShow = TRUE;
  return S_OK;
}

STDMETHODIMP CCandidateList::FinalizeExactCompositionString() {
  if (_tsf && _tsf->IsActive()) {
    const wil::com_ptr_nothrow<WeaselTSF> owner(_tsf);
    owner->_AbortComposition(false);
  }
  return E_NOTIMPL;
}

void CCandidateList::UpdateUI(const ipc_context& ctx,
                              const ipc_status& status) {
  _ui->style().independent_render_mode = _style.independent_render_mode;
  if (_ui->style().inline_preedit) {
    _ui->style().client_caps |= weasel::inline_preedit_capable;
  } else {
    _ui->style().client_caps &= ~weasel::inline_preedit_capable;
  }

  /// In UWP, candidate window will only be shown
  /// if it is owned by active view window
  //_UpdateOwner();
  _ui->Update(ctx, status);
  if (_uiStarted)
    _UpdateUIElement();

  if (status.composing)
    Show(_pbShow);
  else
    Show(FALSE);
}

void CCandidateList::UpdateInputPosition(RECT const& rc) {
  TSF_DIAGNOSTIC(trace_candidate_bounds(_tsf, *_ui, "before_move");)
  _ui->UpdateInputPosition(rc);
  TSF_DIAGNOSTIC(trace_candidate_bounds(_tsf, *_ui, "after_move");)
}

void CCandidateList::Destroy() {
  TSF_TRACE("CandidateDestroy", TSF_OBJECT(_tsf));
  // EndUI();
  Show(FALSE);
  _DisposeUIWindow();
}

void CCandidateList::DestroyAll() {
  // EndUI();
  Show(FALSE);
  _DisposeUIWindowAll();
}
ui_style& CCandidateList::style() {
  // return _ui->style();
  return _style;
}

HWND CCandidateList::_GetActiveWnd() {
  wil::com_ptr_nothrow<ITfDocumentMgr> pDocumentMgr;
  wil::com_ptr_nothrow<ITfContext> pContext;
  wil::com_ptr_nothrow<ITfContextView> pContextView;
  wil::com_ptr_nothrow<ITfThreadMgr> pThreadMgr =
      _tsf ? _tsf->_GetThreadMgr() : nullptr;

  HWND w = NULL;

  // Reset current context
  _pContextDocument = nullptr;

  if (pThreadMgr != nullptr &&
      SUCCEEDED(pThreadMgr->GetFocus(pDocumentMgr.put())) && pDocumentMgr &&
      SUCCEEDED(pDocumentMgr->GetTop(pContext.put())) && pContext &&
      SUCCEEDED(pContext->GetActiveView(pContextView.put())) && pContextView) {
    // Do not reacquire a document after a reentrant owner detach.
    if (_tsf)
      _pContextDocument = pContext;
    pContextView->GetWnd(&w);
  }

  if (w == NULL)
    w = ::GetFocus();
  return w;
}

HRESULT CCandidateList::_UpdateUIElement() {
  auto manager = _uiElementMgr;
  return manager ? manager->UpdateUIElement(uiid) : S_OK;
}

void CCandidateList::StartUI() {
  TSF_TRACE("CandidateStartUI", TSF_OBJECT(_tsf),
            TSF_VALUE(_uiStarted, "started"));
  if (_uiStarted || _uiStarting || !_tsf || !_tsf->IsActive())
    return;
  const wil::com_ptr_nothrow<CCandidateList> self(this);
  _uiStarting = true;
  const auto generation = _uiGeneration;
  auto finish = wil::scope_exit([&] { _uiStarting = false; });
  const wil::com_ptr_nothrow<WeaselTSF> owner(_tsf);
  auto threadManager = owner->_GetThreadMgr();
  wil::com_ptr_nothrow<ITfUIElementMgr> manager;
  if (!threadManager || FAILED(threadManager->QueryInterface(manager.put())))
    return;
  if (!_ui->uiCallback())
    _ui->SetUICallBack([this](size_t* const sel, size_t* const hov,
                              bool* const next, bool* const scroll_next) {
      if (_tsf && _tsf->IsActive()) {
        const wil::com_ptr_nothrow<WeaselTSF> owner(_tsf);
        owner->HandleUICallback(sel, hov, next, scroll_next);
      }
    });
  DWORD id{};
  if (FAILED(manager->BeginUIElement(this, &_pbShow, &id)))
    return;
  // The host can deactivate during BeginUIElement. Balance the just-issued
  // registration even if the original owner has already detached.
  if (!_tsf || !owner->IsActive() || generation != _uiGeneration) {
    manager->EndUIElement(id);
    return;
  }
  uiid = id;
  _uiElementMgr = std::move(manager);
  _uiStarted = true;
  if (_pbShow) {
    _ui->style() = _style;
    _MakeUIWindow();
    if (!_ui_warmed_up && _ui->hwnd() != nullptr) {
      _ui->Refresh();
      _ui->Hide();
      _ui_warmed_up = true;
    }
  }
}

void CCandidateList::EndUI() {
  TSF_TRACE("CandidateEndUI", TSF_OBJECT(_tsf),
            TSF_VALUE(_uiStarted, "started"));
  ++_uiGeneration;
  if (!_uiStarted)
    return;
  const wil::com_ptr_nothrow<CCandidateList> self(this);
  // Invalidate the registration before notifying a potentially reentrant host.
  _uiStarted = false;
  auto manager = std::move(_uiElementMgr);
  const auto id = uiid;
  uiid = 0;
  if (manager)
    manager->EndUIElement(id);
  if (!_uiStarted)
    _DisposeUIWindow();
}

void CCandidateList::DetachOwner() {
  _tsf = nullptr;
  _pContextDocument.reset();
  EndUI();
  DestroyAll();
}

wil::com_ptr_nothrow<ITfContext> CCandidateList::GetContextDocument() {
  return _pContextDocument;
}

void CCandidateList::_DisposeUIWindow() {
  if (_ui == nullptr) {
    return;
  }

  _ui->Destroy();
}

void CCandidateList::_DisposeUIWindowAll() {
  if (_ui == nullptr) {
    return;
  }

  // call _ui->Destroy(true) to clean resources
  _ui->Destroy(true);
  _ui_warmed_up = false;
}

void CCandidateList::_MakeUIWindow() {
  HWND p = _GetActiveWnd();
  _ui->Create(p);
}

void WeaselTSF::_UpdateUI(const ipc_context& ctx, const ipc_status& status) {
  auto candidate = _cand;
  if (candidate)
    candidate->UpdateUI(ctx, status);
}

void WeaselTSF::_ShowUI() {
  if (_cand)
    _cand->Show(TRUE);
}

void WeaselTSF::_HideUI() {
  if (_cand)
    _cand->Show(FALSE);
}

wil::com_ptr_nothrow<ITfContext> WeaselTSF::_GetUIContextDocument() {
  return _cand ? _cand->GetContextDocument() : nullptr;
}

void WeaselTSF::_DeleteCandidateList() {
  if (_cand)
    _cand->Destroy();
}

void WeaselTSF::_SelectCandidateOnCurrentPage(size_t index) {
  client_.select_candidate_on_current_page(index);
  // simulate a VK_SELECT presskey to get data back and DoEditSession
  // the simulated keycode must be the one make TranslateKeycode Non-Zero return
  // fix me: are there any better ways?
  INPUT inputs[2];
  inputs[0].type = INPUT_KEYBOARD;
  inputs[0].ki = {VK_SELECT, 0, 0, 0, 0};
  inputs[1].type = INPUT_KEYBOARD;
  inputs[1].ki = {VK_SELECT, 0, KEYEVENTF_KEYUP, 0, 0};
  ::SendInput(sizeof(inputs) / sizeof(INPUT), inputs, sizeof(INPUT));
}

void WeaselTSF::_HandleMousePageEvent(bool* const nextPage,
                                      bool* const scrollNextPage) {
  // from scrolling event
  if (scrollNextPage) {
    if (_cand->style().paging_on_scroll)
      client_.change_page(!(*scrollNextPage));
    else {
      UINT current_select = 0, cand_count = 0;
      _cand->GetSelection(&current_select);
      _cand->GetCount(&cand_count);
      bool is_reposition = _cand->GetIsReposition();
      int offset = *scrollNextPage ? 1 : -1;
      offset = offset * (is_reposition ? -1 : 1);
      int index = (int)current_select + offset;
      if (index >= 0 && index < (int)cand_count)
        client_.highlight_candidate_on_current_page((size_t)index);
      else {
        key_event ke{0, 0};
        ke.keycode = (index < 0) ? weasel::keysym_code(weasel::keysym::up)
                                 : weasel::keysym_code(weasel::keysym::down);
        client_.process_key_event(ke);
      }
    }
  } else {  // from click event
    client_.change_page(!(*nextPage));
  }
  _UpdateComposition(_pEditSessionContext);
}

void WeaselTSF::_HandleMouseHoverEvent(const size_t index) {
  UINT current_select = 0;
  _cand->GetSelection(&current_select);

  if (index != current_select) {
    client_.highlight_candidate_on_current_page(index);
    _UpdateComposition(_pEditSessionContext);
  }
}

void WeaselTSF::HandleUICallback(size_t* const sel,
                                 size_t* const hov,
                                 bool* const next,
                                 bool* const scroll_next) {
  if (!IsActive())
    return;
  TSF_TRACE("CandidateInteraction", TSF_OBJECT(this),
            TSF_VALUE(sel != nullptr, "selection"),
            TSF_VALUE(hov != nullptr, "hover"),
            TSF_VALUE(next != nullptr || scroll_next != nullptr, "page"));
  if (sel)
    _SelectCandidateOnCurrentPage(*sel);
  else if (hov)
    _HandleMouseHoverEvent(*hov);
  else if (next || scroll_next)
    _HandleMousePageEvent(next, scroll_next);
}
