#pragma once

#include <windows.h>
#include <msctf.h>
#include <wil/com.h>
#include "com/globals.h"
#include "input/tsf_sink_subscription.h"
#include "candidate/tsf_candidate_presentation.h"
#include "composition/tsf_composition_lifetime.h"
#include <memory>
#include <optional>
#include <cstdint>
#include "diagnostics/composition_trace.h"
#include <WeaselIPC.h>
#include <WeaselIPCData.h>

class CCandidateList;
class CLangBarItemButton;
class CCompartmentEventSink;

class WeaselTSF : public ITfTextInputProcessorEx,
                  public ITfThreadMgrEventSink,
                  public ITfTextEditSink,
                  public ITfTextLayoutSink,
                  public ITfKeyEventSink,
                  public ITfCompositionSink,
                  public ITfThreadFocusSink,
                  public ITfActiveLanguageProfileNotifySink,
                  public ITfEditSession,
                  public ITfDisplayAttributeProvider {
 public:
  WeaselTSF();
  ~WeaselTSF();

  /* IUnknown */
  STDMETHODIMP QueryInterface(REFIID riid, void** ppvObject);
  STDMETHODIMP_(ULONG) AddRef();
  STDMETHODIMP_(ULONG) Release();

  /* ITfTextInputProcessor */
  STDMETHODIMP Activate(ITfThreadMgr* pThreadMgr, TfClientId tfClientId);
  STDMETHODIMP Deactivate();

  /* ITfTextInputProcessorEx */
  STDMETHODIMP ActivateEx(ITfThreadMgr* pThreadMgr,
                          TfClientId tfClientId,
                          DWORD dwFlags);

  /* ITfThreadMgrEventSink */
  STDMETHODIMP OnInitDocumentMgr(ITfDocumentMgr* pDocMgr);
  STDMETHODIMP OnUninitDocumentMgr(ITfDocumentMgr* pDocMgr);
  STDMETHODIMP OnSetFocus(ITfDocumentMgr* pDocMgrFocus,
                          ITfDocumentMgr* pDocMgrPrevFocus);
  STDMETHODIMP OnPushContext(ITfContext* pContext);
  STDMETHODIMP OnPopContext(ITfContext* pContext);

  /* ITfTextEditSink */
  STDMETHODIMP OnEndEdit(ITfContext* pic,
                         TfEditCookie ecReadOnly,
                         ITfEditRecord* pEditRecord);

  /* ITfTextLayoutSink */
  STDMETHODIMP OnLayoutChange(ITfContext* pContext,
                              TfLayoutCode lcode,
                              ITfContextView* pContextView);

  /* ITfKeyEventSink */
  STDMETHODIMP OnSetFocus(BOOL fForeground);
  STDMETHODIMP OnTestKeyDown(ITfContext* pContext,
                             WPARAM wParam,
                             LPARAM lParam,
                             BOOL* pfEaten);
  STDMETHODIMP OnKeyDown(ITfContext* pContext,
                         WPARAM wParam,
                         LPARAM lParam,
                         BOOL* pfEaten);
  STDMETHODIMP OnTestKeyUp(ITfContext* pContext,
                           WPARAM wParam,
                           LPARAM lParam,
                           BOOL* pfEaten);
  STDMETHODIMP OnKeyUp(ITfContext* pContext,
                       WPARAM wParam,
                       LPARAM lParam,
                       BOOL* pfEaten);
  STDMETHODIMP OnPreservedKey(ITfContext* pContext,
                              REFGUID rguid,
                              BOOL* pfEaten);

  // ITfThreadFocusSink
  STDMETHODIMP OnSetThreadFocus();
  STDMETHODIMP OnKillThreadFocus();

  /* ITfCompositionSink */
  STDMETHODIMP OnCompositionTerminated(TfEditCookie ecWrite,
                                       ITfComposition* pComposition);

  /* ITfEditSession */
  STDMETHODIMP DoEditSession(TfEditCookie ec);

  /* ITfActiveLanguageProfileNotifySink */
  STDMETHODIMP OnActivated(REFCLSID clsid,
                           REFGUID guidProfile,
                           BOOL isActivated);

  // ITfDisplayAttributeProvider
  STDMETHODIMP EnumDisplayAttributeInfo(
      __RPC__deref_out_opt IEnumTfDisplayAttributeInfo** ppEnum);
  STDMETHODIMP GetDisplayAttributeInfo(
      __RPC__in REFGUID guidInfo,
      __RPC__deref_out_opt ITfDisplayAttributeInfo** ppInfo);

  ///* ITfCompartmentEventSink */
  // STDMETHODIMP OnChange(_In_ REFGUID guid);

  /* Compartments */
  BOOL _IsKeyboardDisabled();
  BOOL _IsKeyboardOpen();
  HRESULT _SetKeyboardOpen(BOOL fOpen);
  HRESULT _GetCompartmentDWORD(DWORD& value, const GUID guid);
  HRESULT _SetCompartmentDWORD(const DWORD& value, const GUID guid);

  /* Composition */
  bool _StartComposition(wil::com_ptr_nothrow<ITfContext> pContext,
                         BOOL fCUASWorkaroundEnabled,
                         TsfCompositionLifetime::Purpose purpose,
                         std::optional<TsfCandidatePresentation::Revision>
                             pending_revision = std::nullopt,
                         bool discard_external = false);
  void _EndComposition(wil::com_ptr_nothrow<ITfContext> pContext,
                       BOOL clear,
                       BOOL endUI = TRUE TSF_TRACE_CALLER_DECL);
  // Both response and start callbacks already hold a writable edit cookie.
  void _PreparePendingUI(TfEditCookie ec,
                         wil::com_ptr_nothrow<ITfContext> document,
                         TsfCandidatePresentation::Revision revision,
                         bool allow_inline_write = true);
  bool _IsPendingUIRevision(ITfContext* document,
                            TsfCandidatePresentation::Revision revision) const;
  TsfCandidatePresentation::Revision _CandidatePositionRevision() const {
    return _candidatePresentation.revision();
  }
  bool _CanUpdateCompositionPosition(
      TsfCandidatePresentation::Revision revision) const {
    return _candidatePresentation.may_position(revision);
  }
  void _UpdateComposition(wil::com_ptr_nothrow<ITfContext> pContext);
  BOOL _IsComposing();
  BOOL _IsCurrentComposition(ITfComposition* pComposition);
  void _SetComposition(wil::com_ptr_nothrow<ITfComposition> pComposition,
                       std::shared_ptr<TsfCompositionLifetime> lifetime);
  void _SetCompositionPosition(const RECT& rc,
                               ITfContext* document,
                               TsfCandidatePresentation::Revision revision);
  BOOL _UpdateCompositionWindow(wil::com_ptr_nothrow<ITfContext> pContext);
  // Publish UI data after the matching preedit and position have been updated.
  void _FlushPendingUI(ITfContext* document,
                       TsfCandidatePresentation::Revision revision);
  void _FinalizeComposition();
  void _AbortComposition(bool clear = true,
                         bool notify_engine = true TSF_TRACE_CALLER_DECL);

  /* Language bar */
  HWND _GetFocusedContextWindow();
  void _HandleLangBarMenuSelect(UINT wID);

  /* IPC */
  bool _EnsureServerConnected();

  /* UI */
  void _UpdateUI(const weasel::Context& ctx, const weasel::Status& status);
  void _ShowUI();
  void _HideUI();
  wil::com_ptr_nothrow<ITfContext> _GetUIContextDocument();

  /* Display Attribute */
  void _ClearCompositionDisplayAttributes(TfEditCookie ec,
                                          ITfContext* pContext,
                                          ITfComposition* composition);
  BOOL _SetCompositionDisplayAttributes(TfEditCookie ec,
                                        _In_ ITfContext* pContext,
                                        ITfRange* pRangeComposition);
  BOOL _InitDisplayAttributeGuidAtom();

  wil::com_ptr_nothrow<ITfThreadMgr> _GetThreadMgr() { return _pThreadMgr; }
  bool IsActive() const { return _pThreadMgr && !_deactivating; }
  std::uint64_t ActivationGeneration() const { return _activationGeneration; }
  bool IsActiveGeneration(std::uint64_t generation) const {
    return IsActive() && generation == _activationGeneration;
  }
  std::uint64_t FocusGeneration() const { return _focusGeneration; }
#ifdef WEASEL_TSF_DIAGNOSTICS
  std::uint64_t CompositionGeneration() const { return _compositionGeneration; }
#endif
  bool IsCurrentFocusGeneration(std::uint64_t generation) const {
    return IsActive() && generation == _focusGeneration;
  }
  HRESULT HandleResponse(TfEditCookie ec,
                         wil::com_ptr_nothrow<ITfContext> document);
  void HandleUICallback(size_t* const sel,
                        size_t* const hov,
                        bool* const next,
                        bool* const scroll_next);

 private:
  /* ui callback functions private */
  void _SelectCandidateOnCurrentPage(const size_t index);
  void _HandleMouseHoverEvent(const size_t index);
  void _HandleMousePageEvent(bool* const nextPage, bool* const scrollNextPage);
  /* TSF Related */
  BOOL _InitThreadMgrEventSink();
  void _UninitThreadMgrEventSink();
  // ITfThreadFocusSink
  BOOL _InitThreadFocusSink();
  void _UninitThreadFocusSink();

  BOOL _InitTextEditSink(wil::com_ptr_nothrow<ITfDocumentMgr> pDocMgr);

  BOOL _InitKeyEventSink();
  void _UninitKeyEventSink();
  void _ProcessKeyEvent(WPARAM wParam, LPARAM lParam, BOOL* pfEaten);

  BOOL _InitLanguageBar();
  void _UninitLanguageBar();
  void _UpdateLanguageBar(weasel::Status stat);
  void _ShowLanguageBar(BOOL show);
  void _EnableLanguageBar(BOOL enable);

  BOOL _InsertText(wil::com_ptr_nothrow<ITfContext> pContext,
                   const std::wstring& ext);

  void _DeleteCandidateList();
  void _ResetPendingUI(bool invalidate_focus = false);

  BOOL _InitCompartment();
  void _UninitCompartment();
  HRESULT _HandleCompartment(REFGUID guidCompartment);

  void _Reconnect();
  std::wstring _GetRootDir();

  // Declared before other owned objects so the DLL remains pinned during
  // cleanup.
  TsfModuleReference _module;
  wil::com_ptr_nothrow<ITfThreadMgr> _pThreadMgr;
  TfClientId _tfClientId = TF_CLIENTID_NULL;
  TsfSinkSubscription _threadMgrSink, _threadFocusSink;
  wil::com_ptr_nothrow<ITfKeystrokeMgr> _keySinkManager;
  TfClientId _keySinkClientId = TF_CLIENTID_NULL;

  wil::com_ptr_nothrow<ITfContext> _pTextEditSinkContext;
  TsfSinkSubscription _textEditSink, _textLayoutSink;
  BYTE _lpbKeyState[256]{};
  BOOL _fTestKeyDownPending = FALSE, _fTestKeyUpPending = FALSE;

  wil::com_ptr_nothrow<ITfContext> _pEditSessionContext;
  std::wstring _editSessionText;

  wil::com_ptr_nothrow<CCompartmentEventSink> _pKeyboardCompartmentSink;
  wil::com_ptr_nothrow<CCompartmentEventSink> _pConvertionCompartmentSink;

  wil::com_ptr_nothrow<ITfComposition> _pComposition;
  // Every queued write/end retains the state of the composition it captured.
  std::shared_ptr<TsfCompositionLifetime> _compositionLifetime;

  wil::com_ptr_nothrow<ITfLangBarItemMgr> _langBarManager;
  wil::com_ptr_nothrow<CLangBarItemButton> _pLangBarButton;

  wil::com_ptr_nothrow<CCandidateList> _cand;

  LONG _cRef = 1;  // COM ref count
  bool _deactivating = false;
  std::uint64_t _activationGeneration = 0;
  std::uint64_t _focusGeneration = 0;
#ifdef WEASEL_TSF_DIAGNOSTICS
  std::uint64_t _compositionGeneration = 0;
#endif
  unsigned int _reconnectRetries = 0;
  ULONGLONG retry_reconnect_at_ = 0;

  /* CUAS Candidate Window Position Workaround */
  BOOL _fCUASWorkaroundTested = FALSE, _fCUASWorkaroundEnabled = FALSE;

  /* Weasel Related */
  weasel::Client m_client;

  /* IME status */
  weasel::Status _status;

  // guidatom for the display attibute.
  TfGuidAtom _gaDisplayAttributeInput{};
  BOOL _async_edit = false;
  BOOL _committed = false;
  BOOL _isToOpenClose = false;
  std::shared_ptr<weasel::Context> _pendingUIContext;
  wil::com_ptr_nothrow<ITfContext> _pendingUIDocument;
  weasel::Status _pendingUIStatus;
  TsfCandidatePresentation _candidatePresentation;
};
