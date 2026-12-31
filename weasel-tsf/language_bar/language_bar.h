#pragma once
#include <windows.h>
#include <wil/com.h>
#include <msctf.h>
#include <WeaselUI.h>
#include "../com/globals.h"

class CCandidateList;
class WeaselTSF;

class CLangBarItemButton : public ITfLangBarItemButton, public ITfSource {
 public:
  CLangBarItemButton(WeaselTSF* pTextService,
                     REFGUID guid,
                     CCandidateList* candidate);
  ~CLangBarItemButton();

  /* IUnknown */
  STDMETHODIMP QueryInterface(REFIID riid, void** ppvObject);
  STDMETHODIMP_(ULONG) AddRef();
  STDMETHODIMP_(ULONG) Release();

  /* ITfLangBarItem */
  STDMETHODIMP GetInfo(TF_LANGBARITEMINFO* pInfo);
  STDMETHODIMP GetStatus(DWORD* pdwStatus);
  STDMETHODIMP Show(BOOL fShow);
  STDMETHODIMP GetTooltipString(BSTR* pbstrToolTip);

  /* ITfLangBarItemButton */
  STDMETHODIMP OnClick(TfLBIClick click, POINT pt, const RECT* prcArea);
  STDMETHODIMP InitMenu(ITfMenu* pMenu);
  STDMETHODIMP OnMenuSelect(UINT wID);
  STDMETHODIMP GetIcon(HICON* phIcon);
  STDMETHODIMP GetText(BSTR* pbstrText);

  /* ITfSource */
  STDMETHODIMP AdviseSink(REFIID riid, IUnknown* punk, DWORD* pdwCookie);
  STDMETHODIMP UnadviseSink(DWORD dwCookie);
  BOOL IsLangBarDisabled() { return (_status & TF_LBI_STATUS_DISABLED); }

  void UpdateWeaselStatus(weasel::Status stat);
  void SetLangbarStatus(DWORD dwStatus, BOOL fSet);
  void DetachOwner() { _pTextService = nullptr; }
  void ClearSink() { _pLangBarItemSink.reset(); }

 private:
  TsfModuleReference _module;
  GUID _guid;
  WeaselTSF* _pTextService;  // Non-owning STA observer.
  wil::com_ptr_nothrow<CCandidateList>
      _candidate;  // Keeps the referenced style alive.
  wil::com_ptr_nothrow<ITfLangBarItemSink> _pLangBarItemSink;
  LONG _cRef; /* COM Reference count */
  DWORD _status;
  bool ascii_mode;
  const wchar_t* _localized_label;
  const wchar_t* _localized_tooltip;
  weasel::UIStyle& _style;
  std::wstring _current_schema_zhung_icon;
  std::wstring _current_schema_ascii_icon;
};
