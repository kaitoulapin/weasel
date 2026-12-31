module;
#include "../com/globals.h"
#include <ipc/model.h>
#include "../diagnostics/composition_trace.h"
#include <windows.h>
#include <msctf.h>

module weasel.tsf;
import weasel.tsf.ipc_client;
import :service;

import weasel.tsf.display_attribute;

import std;

STDMETHODIMP tsf_service::EnumDisplayAttributeInfo(
    __RPC__deref_out_opt IEnumTfDisplayAttributeInfo** result) {
  if (!result)
    return E_INVALIDARG;
  *result = nullptr;
  auto attributes =
      make_display_attribute_object<tsf_display_attribute_enumerator>();
  if (!attributes)
    return E_OUTOFMEMORY;
  *result = attributes.detach();
  return S_OK;
}

STDMETHODIMP tsf_service::GetDisplayAttributeInfo(
    __RPC__in REFGUID guid,
    __RPC__deref_out_opt ITfDisplayAttributeInfo** result) {
  if (!result)
    return E_INVALIDARG;
  *result = nullptr;
  if (!IsEqualGUID(guid, display_attribute_input_guid))
    return E_INVALIDARG;
  auto attribute = make_display_attribute_object<tsf_display_attribute_info>();
  if (!attribute)
    return E_OUTOFMEMORY;
  *result = attribute.detach();
  return S_OK;
}
