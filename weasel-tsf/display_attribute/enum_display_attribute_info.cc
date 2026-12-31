module;
#include <windows.h>
#include <msctf.h>
#include <cassert>

module weasel.tsf.display_attribute;

STDMETHODIMP tsf_display_attribute_enumerator::QueryInterface(
    REFIID riid,
    _Outptr_ void** object) {
  if (!object)
    return E_INVALIDARG;
  *object = nullptr;
  if (IsEqualIID(riid, IID_IUnknown) ||
      IsEqualIID(riid, IID_IEnumTfDisplayAttributeInfo)) {
    *object = static_cast<IEnumTfDisplayAttributeInfo*>(this);
    AddRef();
    return S_OK;
  }
  return E_NOINTERFACE;
}

STDMETHODIMP_(ULONG) tsf_display_attribute_enumerator::AddRef() {
  return ++ref_count_;
}
STDMETHODIMP_(ULONG) tsf_display_attribute_enumerator::Release() {
  const auto remaining = --ref_count_;
  assert(remaining >= 0);
  if (remaining == 0)
    delete this;
  return remaining;
}

STDMETHODIMP tsf_display_attribute_enumerator::Clone(
    _Out_ IEnumTfDisplayAttributeInfo** result) {
  if (!result)
    return E_INVALIDARG;
  *result = nullptr;
  auto clone =
      make_display_attribute_object<tsf_display_attribute_enumerator>();
  if (!clone)
    return E_OUTOFMEMORY;
  clone->exhausted_ = exhausted_;
  *result = clone.detach();
  return S_OK;
}

STDMETHODIMP tsf_display_attribute_enumerator::Next(
    ULONG count,
    __RPC__out_ecount_part(count, *fetched) ITfDisplayAttributeInfo** info,
    __RPC__out ULONG* fetched) {
  // Keep the legacy zero-count behavior, including leaving fetched unchanged.
  if (count == 0)
    return S_OK;
  if (!info)
    return E_INVALIDARG;
  *info = nullptr;
  if (exhausted_) {
    if (fetched)
      *fetched = 0;
    return S_FALSE;
  }
  auto attribute = make_display_attribute_object<tsf_display_attribute_info>();
  if (!attribute)
    return E_OUTOFMEMORY;
  *info = attribute.detach();
  exhausted_ = true;
  if (fetched)
    *fetched = 1;
  return count == 1 ? S_OK : S_FALSE;
}

STDMETHODIMP tsf_display_attribute_enumerator::Reset() {
  exhausted_ = false;
  return S_OK;
}

STDMETHODIMP tsf_display_attribute_enumerator::Skip(ULONG count) {
  if (count == 0)
    return S_OK;
  const bool consumed = !exhausted_ && count == 1;
  exhausted_ = true;
  return consumed ? S_OK : S_FALSE;
}
