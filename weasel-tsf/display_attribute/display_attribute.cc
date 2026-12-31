#include <windows.h>
#include <msctf.h>
#include <wil/com.h>
#include <oleauto.h>
#include "../weasel_tsf.h"

void WeaselTSF::_ClearCompositionDisplayAttributes(
    TfEditCookie ec,
    ITfContext* pContext,
    ITfComposition* composition) {
  wil::com_ptr_nothrow<ITfRange> range;
  if (!composition || !pContext || FAILED(composition->GetRange(range.put())))
    return;
  wil::com_ptr_nothrow<ITfProperty> property;
  if (SUCCEEDED(pContext->GetProperty(GUID_PROP_ATTRIBUTE, property.put())) &&
      property)
    property->Clear(ec, range.get());
}

BOOL WeaselTSF::_SetCompositionDisplayAttributes(TfEditCookie ec,
                                                 ITfContext* pContext,
                                                 ITfRange* pRangeComposition) {
  wil::com_ptr_nothrow<ITfRange> ownedRange;
  if (!pContext)
    return FALSE;
  if (!pRangeComposition) {
    if (!_pComposition || FAILED(_pComposition->GetRange(ownedRange.put())))
      return FALSE;
    pRangeComposition = ownedRange.get();
  }
  wil::com_ptr_nothrow<ITfProperty> property;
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
