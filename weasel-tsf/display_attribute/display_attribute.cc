module;
#include "../com/globals.h"
#include <ipc/model.h>
#include "../diagnostics/composition_trace.h"
#include <windows.h>
#include <msctf.h>
#include <wil/com.h>
#include <oleauto.h>
#include <bit>

module weasel.tsf;
import weasel.tsf.ipc_client;
import :service;

void tsf_service::clear_composition_display_attributes(
    TfEditCookie ec,
    ITfContext* context,
    ITfComposition* composition) {
  wil::com_ptr_nothrow<ITfRange> range;
  if (!composition || !context || FAILED(composition->GetRange(range.put())))
    return;
  wil::com_ptr_nothrow<ITfProperty> property;
  if (SUCCEEDED(context->GetProperty(GUID_PROP_ATTRIBUTE, property.put())) &&
      property)
    property->Clear(ec, range.get());
}

BOOL tsf_service::set_composition_display_attributes(
    TfEditCookie ec,
    ITfContext* context,
    ITfRange* composition_range) {
  wil::com_ptr_nothrow<ITfRange> owned_range;
  if (!context)
    return FALSE;
  if (!composition_range) {
    if (!active_composition_.current() ||
        FAILED(active_composition_.current()->GetRange(owned_range.put())))
      return FALSE;
    composition_range = owned_range.get();
  }
  wil::com_ptr_nothrow<ITfProperty> property;
  if (!composition_range ||
      FAILED(context->GetProperty(GUID_PROP_ATTRIBUTE, property.put())) ||
      !property)
    return FALSE;
  VARIANT var{};
  // VARIANT carries its required type tag in the SDK union layout.
  //
  // NOLINTNEXTLINE(cppcoreguidelines-pro-type-union-access)
  var.vt = VT_I4;
  // VT_I4 selects this VARIANT union member by the Win32 ABI.
  //
  // NOLINTNEXTLINE(cppcoreguidelines-pro-type-union-access)
  var.lVal = std::bit_cast<LONG>(display_attribute_input_atom_);
  return property->SetValue(ec, composition_range, &var) == S_OK;
}

BOOL tsf_service::init_display_attribute_guid_atom() {
  wil::com_ptr_nothrow<ITfCategoryMgr> category_manager;
  if (FAILED(CoCreateInstance(CLSID_TF_CategoryMgr, nullptr,
                              CLSCTX_INPROC_SERVER, IID_ITfCategoryMgr,
                              category_manager.put_void())))
    return FALSE;
  return category_manager->RegisterGUID(display_attribute_input_guid,
                                        &display_attribute_input_atom_) == S_OK;
}
