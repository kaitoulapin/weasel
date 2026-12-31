module;
#include <windows.h>
#include <msctf.h>
#include <cassert>
#include <oleauto.h>
#include "../com/globals.h"

module weasel.tsf.display_attribute;

import weasel.localization;

namespace {
// Change underline style only; the host owns the colors.
constexpr TF_DISPLAYATTRIBUTE input_attribute = {
    {TF_CT_NONE, 0}, {TF_CT_NONE, 0}, TF_LS_DOT,
    FALSE,           {TF_CT_NONE, 0}, TF_ATTR_INPUT};
}  // namespace

STDMETHODIMP tsf_display_attribute_info::QueryInterface(
    REFIID riid,
    _Outptr_ void** object) {
  if (!object)
    return E_INVALIDARG;
  *object = nullptr;
  if (IsEqualIID(riid, IID_IUnknown) ||
      IsEqualIID(riid, IID_ITfDisplayAttributeInfo)) {
    *object = static_cast<ITfDisplayAttributeInfo*>(this);
    AddRef();
    return S_OK;
  }
  return E_NOINTERFACE;
}

STDMETHODIMP_(ULONG) tsf_display_attribute_info::AddRef() {
  return ++ref_count_;
}
STDMETHODIMP_(ULONG) tsf_display_attribute_info::Release() {
  const auto remaining = --ref_count_;
  assert(remaining >= 0);
  if (remaining == 0)
    delete this;
  return remaining;
}

STDMETHODIMP tsf_display_attribute_info::GetGUID(_Out_ GUID* guid) {
  if (!guid)
    return E_INVALIDARG;
  *guid = display_attribute_input_guid;
  return S_OK;
}

STDMETHODIMP tsf_display_attribute_info::GetDescription(
    _Out_ BSTR* description) {
  if (!description)
    return E_INVALIDARG;
  // Querying metadata is not part of composition or attribute lookup.
  static const auto* localized = weasel::native_text(
      weasel::native_ui_language(), weasel::native_message::display_attribute);
  *description = SysAllocString(localized);
  return *description ? S_OK : E_OUTOFMEMORY;
}

STDMETHODIMP tsf_display_attribute_info::GetAttributeInfo(
    _Out_ TF_DISPLAYATTRIBUTE* attribute) {
  if (!attribute)
    return E_INVALIDARG;
  *attribute = input_attribute;
  return S_OK;
}

STDMETHODIMP tsf_display_attribute_info::SetAttributeInfo(
    _In_ const TF_DISPLAYATTRIBUTE*) {
  return E_NOTIMPL;
}

STDMETHODIMP tsf_display_attribute_info::Reset() {
  return SetAttributeInfo(&input_attribute);
}
