#include "stdafx.h"

#include "WeaselTSF.h"

void WeaselTSF::_ClearCompositionDisplayAttributes(
    TfEditCookie ec,
    ITfContext* pContext,
    ITfComposition* composition) {
  com_ptr<ITfRange> range;
  if (!composition || !pContext || FAILED(composition->GetRange(range.put())))
    return;
  com_ptr<ITfProperty> property;
  if (SUCCEEDED(pContext->GetProperty(GUID_PROP_ATTRIBUTE, property.put())) &&
      property)
    property->Clear(ec, range.get());
}

BOOL WeaselTSF::_SetCompositionDisplayAttributes(TfEditCookie ec,
                                                 ITfContext* pContext,
                                                 ITfRange* pRangeComposition) {
  com_ptr<ITfRange> ownedRange;
  if (!pContext)
    return FALSE;
  if (!pRangeComposition) {
    if (!_pComposition || FAILED(_pComposition->GetRange(ownedRange.put())))
      return FALSE;
    pRangeComposition = ownedRange.get();
  }
  com_ptr<ITfProperty> property;
  if (!pRangeComposition ||
      FAILED(pContext->GetProperty(GUID_PROP_ATTRIBUTE, property.put())) ||
      !property)
    return FALSE;
  VARIANT var{};
  var.vt = VT_I4;
  var.lVal = _gaDisplayAttributeInput;
  return property->SetValue(ec, pRangeComposition, &var) == S_OK;
}

BOOL WeaselTSF::_InitDisplayAttributeGuidAtom() {
  ITfCategoryMgr* pCategoryMgr = nullptr;
  HRESULT hr =
      CoCreateInstance(CLSID_TF_CategoryMgr, nullptr, CLSCTX_INPROC_SERVER,
                       IID_ITfCategoryMgr, (void**)&pCategoryMgr);

  if (FAILED(hr)) {
    return FALSE;
  }

  hr = pCategoryMgr->RegisterGUID(c_guidDisplayAttributeInput,
                                  &_gaDisplayAttributeInput);
  if (FAILED(hr)) {
    goto Exit;
  }

Exit:
  pCategoryMgr->Release();

  return (hr == S_OK);
}
