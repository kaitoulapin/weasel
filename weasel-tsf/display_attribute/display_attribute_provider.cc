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
    __RPC__deref_out_opt IEnumTfDisplayAttributeInfo** ppEnum) {
  CEnumDisplayAttributeInfo* pAttributeEnum = nullptr;

  if (ppEnum == nullptr) {
    return E_INVALIDARG;
  }

  *ppEnum = nullptr;

  pAttributeEnum = new (std::nothrow) CEnumDisplayAttributeInfo();
  if (pAttributeEnum == nullptr) {
    return E_OUTOFMEMORY;
  }

  *ppEnum = pAttributeEnum;

  return S_OK;
}

STDMETHODIMP tsf_service::GetDisplayAttributeInfo(
    __RPC__in REFGUID guidInfo,
    __RPC__deref_out_opt ITfDisplayAttributeInfo** ppInfo) {
  if (ppInfo == nullptr) {
    return E_INVALIDARG;
  }

  *ppInfo = nullptr;

  if (IsEqualGUID(guidInfo, display_attribute_input_guid)) {
    *ppInfo = new (std::nothrow) CDisplayAttributeInfoInput();
    if ((*ppInfo) == nullptr) {
      return E_OUTOFMEMORY;
    }
  } else {
    return E_INVALIDARG;
  }

  return S_OK;
}
