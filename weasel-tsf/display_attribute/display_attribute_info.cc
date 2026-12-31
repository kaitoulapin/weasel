module;
#include <windows.h>
#include <msctf.h>
#include <cassert>
#include <oleauto.h>
#include "../com/globals.h"

module weasel.tsf.display_attribute;

import weasel.localization;

const WCHAR _daiInputName[] = L"DisplayAttributeInput";

// change style only, leave color to app
const TF_DISPLAYATTRIBUTE _daiDisplayAttribute = {
    {TF_CT_NONE, 0},  // text color
    {TF_CT_NONE, 0},  // background color (TF_CT_NONE => app default)
    TF_LS_DOT,        // underline style
    FALSE,            // underline boldness
    {TF_CT_NONE, 0},  // underline color
    TF_ATTR_INPUT     // attribute info
};

CDisplayAttributeInfoInput::CDisplayAttributeInfoInput() {
  dll_add_ref();
  _refCount = 1;

  _pguid = &display_attribute_input_guid;
  _pDisplayAttribute = &_daiDisplayAttribute;
  _pValueName = _daiInputName;
}

CDisplayAttributeInfoInput::~CDisplayAttributeInfoInput() {
  dll_release();
}

STDMETHODIMP CDisplayAttributeInfoInput::QueryInterface(
    REFIID riid,
    _Outptr_ void** ppvObj) {
  if (ppvObj == nullptr)
    return E_INVALIDARG;

  *ppvObj = nullptr;

  if (IsEqualIID(riid, IID_IUnknown) ||
      IsEqualIID(riid, IID_ITfDisplayAttributeInfo)) {
    *ppvObj = (ITfDisplayAttributeInfo*)this;
  }

  if (*ppvObj) {
    AddRef();
    return S_OK;
  }

  return E_NOINTERFACE;
}

ULONG CDisplayAttributeInfoInput::AddRef(void) {
  return ++_refCount;
}

ULONG CDisplayAttributeInfoInput::Release(void) {
  LONG cr = --_refCount;

  assert(_refCount >= 0);

  if (_refCount == 0) {
    delete this;
  }

  return cr;
}

STDMETHODIMP CDisplayAttributeInfoInput::GetGUID(_Out_ GUID* pguid) {
  if (pguid == nullptr)
    return E_INVALIDARG;

  if (_pguid == nullptr)
    return E_FAIL;

  *pguid = *_pguid;

  return S_OK;
}

STDMETHODIMP CDisplayAttributeInfoInput::GetDescription(_Out_ BSTR* pbstrDesc) {
  BSTR tempDesc;

  if (pbstrDesc == nullptr) {
    return E_INVALIDARG;
  }

  *pbstrDesc = nullptr;

  // Querying metadata is not part of composition or attribute lookup.
  static const auto* description = weasel::native_text(
      weasel::native_ui_language(), weasel::native_message::display_attribute);
  if ((tempDesc = SysAllocString(description)) == nullptr) {
    return E_OUTOFMEMORY;
  }

  *pbstrDesc = tempDesc;

  return S_OK;
}

STDMETHODIMP CDisplayAttributeInfoInput::GetAttributeInfo(
    _Out_ TF_DISPLAYATTRIBUTE* ptfDisplayAttr) {
  if (ptfDisplayAttr == nullptr) {
    return E_INVALIDARG;
  }

  *ptfDisplayAttr = *_pDisplayAttribute;

  return S_OK;
}

STDMETHODIMP CDisplayAttributeInfoInput::SetAttributeInfo(
    _In_ const TF_DISPLAYATTRIBUTE* /*ptfDisplayAttr*/) {
  return E_NOTIMPL;
}

STDMETHODIMP CDisplayAttributeInfoInput::Reset() {
  return SetAttributeInfo(_pDisplayAttribute);
}
