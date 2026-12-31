module;
#include "../com/globals.h"
#include <ipc/model.h>
#include "../diagnostics/composition_trace.h"
#include <windows.h>
#include <msctf.h>
#include <wil/com.h>
#include <wil/resource.h>
#include <cassert>
#include <oleauto.h>
#include <resource.h>

module weasel.tsf;
import weasel.tsf.ipc_client;
import :service;
import :candidate;
import :language_bar;
import :compartment;

import weasel.tsf.response_parser;

import std;

STDMETHODIMP tsf_compartment_event_sink::QueryInterface(
    REFIID riid,
    _Outptr_ void** ppv_obj) {
  if (ppv_obj == nullptr)
    return E_INVALIDARG;

  *ppv_obj = nullptr;

  if (IsEqualIID(riid, IID_IUnknown) ||
      IsEqualIID(riid, IID_ITfCompartmentEventSink)) {
    *ppv_obj = static_cast<ITfCompartmentEventSink*>(this);
  }

  if (*ppv_obj) {
    AddRef();
    return S_OK;
  }

  return E_NOINTERFACE;
}

STDMETHODIMP_(ULONG) tsf_compartment_event_sink::AddRef() {
  return ++ref_count_;
}

STDMETHODIMP_(ULONG) tsf_compartment_event_sink::Release() {
  LONG cr = --ref_count_;

  assert(ref_count_ >= 0);

  if (ref_count_ == 0) {
    delete this;
  }

  return cr;
}

STDMETHODIMP tsf_compartment_event_sink::OnChange(REFGUID guid_compartment) {
  // Keep a local copy in case the callback triggers deactivation, which clears
  // the stored callable and unadvises this object.
  const wil::com_ptr_nothrow<tsf_compartment_event_sink> self(this);
  auto callback = callback_;
  return callback ? callback(guid_compartment) : S_OK;
}

HRESULT tsf_compartment_event_sink::advise(
    wil::com_ptr_nothrow<IUnknown> source,
    REFGUID guid_compartment) {
  wil::com_ptr_nothrow<ITfCompartmentMgr> manager;
  HRESULT hr = source->QueryInterface(manager.put());
  if (FAILED(hr))
    return hr;
  wil::com_ptr_nothrow<ITfCompartment> compartment;
  hr = manager->GetCompartment(guid_compartment, compartment.put());
  if (FAILED(hr))
    return hr;
  return subscription_.advise(compartment.get(), IID_ITfCompartmentEventSink,
                              static_cast<ITfCompartmentEventSink*>(this));
}

HRESULT tsf_compartment_event_sink::unadvise() {
  callback_ = {};
  return subscription_.reset();
}

namespace {
// TSF compartment values are VARIANTs, even for integer-only flags.
HRESULT read_compartment_long(ITfCompartmentMgr& manager,
                              REFGUID guid,
                              LONG& value) {
  wil::com_ptr_nothrow<ITfCompartment> compartment;
  const auto found = manager.GetCompartment(guid, compartment.put());
  if (found != S_OK)
    return found;
  if (!compartment)
    return E_UNEXPECTED;
  wil::unique_variant variant;
  const auto result = compartment->GetValue(variant.addressof());
  if (result != S_OK)
    return result;
  // The Windows VARIANT discriminator must be checked before its payload.
  // NOLINTNEXTLINE(cppcoreguidelines-pro-type-union-access)
  if (variant.vt != VT_I4)
    return S_FALSE;
  // NOLINTNEXTLINE(cppcoreguidelines-pro-type-union-access)
  value = variant.lVal;
  return S_OK;
}

HRESULT write_compartment_long(ITfCompartmentMgr& manager,
                               TfClientId client,
                               REFGUID guid,
                               LONG value) {
  wil::com_ptr_nothrow<ITfCompartment> compartment;
  const auto result = manager.GetCompartment(guid, compartment.put());
  if (result != S_OK)
    return result;
  if (!compartment)
    return E_UNEXPECTED;
  wil::unique_variant variant;
  // VT_I4 selects the corresponding signed 32-bit Windows payload.
  // NOLINTNEXTLINE(cppcoreguidelines-pro-type-union-access)
  variant.vt = VT_I4;
  // NOLINTNEXTLINE(cppcoreguidelines-pro-type-union-access)
  variant.lVal = value;
  return compartment->SetValue(client, variant.addressof());
}
}  // namespace

BOOL tsf_service::is_keyboard_disabled() {
  if (!is_active())
    return TRUE;
  wil::com_ptr_nothrow<ITfDocumentMgr> focus;
  if (thread_mgr_->GetFocus(focus.put()) != S_OK || !focus)
    return TRUE;
  wil::com_ptr_nothrow<ITfContext> context;
  if (focus->GetTop(context.put()) != S_OK || !context)
    return TRUE;
  wil::com_ptr_nothrow<ITfCompartmentMgr> manager;
  if (context->QueryInterface(manager.put()) != S_OK || !manager)
    return FALSE;

  // Preserve the legacy precedence: an available empty-context flag wins.
  LONG disabled = FALSE;
  read_compartment_long(*manager, GUID_COMPARTMENT_KEYBOARD_DISABLED, disabled);
  read_compartment_long(*manager, GUID_COMPARTMENT_EMPTYCONTEXT, disabled);
  return disabled;
}

BOOL tsf_service::is_keyboard_open() {
  if (!is_active())
    return FALSE;
  wil::com_ptr_nothrow<ITfCompartmentMgr> manager;
  LONG open = FALSE;
  if (thread_mgr_->QueryInterface(manager.put()) == S_OK && manager)
    read_compartment_long(*manager, GUID_COMPARTMENT_KEYBOARD_OPENCLOSE, open);
  return open;
}

HRESULT tsf_service::set_keyboard_open(BOOL f_open) {
  if (!is_active())
    return E_FAIL;
  wil::com_ptr_nothrow<ITfCompartmentMgr> manager;
  const auto result = thread_mgr_->QueryInterface(manager.put());
  if (result != S_OK)
    return result;
  if (!manager)
    return E_UNEXPECTED;
  return write_compartment_long(*manager, client_id_,
                                GUID_COMPARTMENT_KEYBOARD_OPENCLOSE, f_open);
}

HRESULT tsf_service::get_compartment_dword(DWORD& value, const GUID guid) {
  if (!is_active())
    return E_FAIL;
  wil::com_ptr_nothrow<ITfCompartmentMgr> manager;
  const auto result = thread_mgr_->QueryInterface(manager.put());
  if (result != S_OK)
    return result;
  if (!manager)
    return E_UNEXPECTED;
  LONG raw = 0;
  const auto read = read_compartment_long(*manager, guid, raw);
  if (read == S_OK)
    value = std::bit_cast<DWORD>(raw);
  return read;
}

HRESULT tsf_service::set_compartment_dword(const DWORD& value,
                                           const GUID guid) {
  if (!is_active())
    return E_FAIL;
  wil::com_ptr_nothrow<ITfCompartmentMgr> manager;
  const auto result = thread_mgr_->QueryInterface(manager.put());
  if (result != S_OK)
    return result;
  if (!manager)
    return E_UNEXPECTED;
  return write_compartment_long(*manager, client_id_, guid,
                                std::bit_cast<LONG>(value));
}

BOOL tsf_service::init_compartment() {
  auto callback = [this](REFGUID guid) -> HRESULT {
    if (!is_active())
      return S_OK;
    const wil::com_ptr_nothrow<tsf_service> owner(this);
    return owner->handle_compartment(guid);
  };
  wil::com_ptr_nothrow<tsf_compartment_event_sink> keyboard;
  // Adopt the COM object's initial reference.
  // NOLINTNEXTLINE(cppcoreguidelines-owning-memory)
  keyboard.attach(new tsf_compartment_event_sink(callback));
  keyboard_compartment_sink_ = keyboard;
  if (FAILED(keyboard->advise(thread_mgr_.get(),
                              GUID_COMPARTMENT_KEYBOARD_OPENCLOSE)) ||
      !is_active())
    return FALSE;

  wil::com_ptr_nothrow<tsf_compartment_event_sink> conversion;
  // Adopt the COM object's initial reference.
  // NOLINTNEXTLINE(cppcoreguidelines-owning-memory)
  conversion.attach(new tsf_compartment_event_sink(callback));
  conversion_compartment_sink_ = conversion;
  return SUCCEEDED(conversion->advise(
             thread_mgr_.get(),
             GUID_COMPARTMENT_KEYBOARD_INPUTMODE_CONVERSION)) &&
         is_active();
}

void tsf_service::uninit_compartment() {
  auto keyboard = std::move(keyboard_compartment_sink_);
  auto conversion = std::move(conversion_compartment_sink_);
  if (keyboard)
    keyboard->unadvise();
  if (conversion)
    conversion->unadvise();
}

HRESULT tsf_service::handle_compartment(REFGUID guid_compartment) {
  if (!is_active())
    return S_OK;
  if (IsEqualGUID(guid_compartment, GUID_COMPARTMENT_KEYBOARD_OPENCLOSE)) {
    if (keyboard_open_close_enabled_) {
      BOOL keyboard_open = is_keyboard_open();
      // clear composition when close keyboard
      if (!keyboard_open && edit_session_context_) {
        client_.clear_composition();
        end_composition(edit_session_context_, true);
      }
      enable_language_bar(keyboard_open);
      update_language_bar(status_);
    } else {
      status_.ascii_mode = !status_.ascii_mode;
      set_keyboard_open(true);
      if (lang_bar_button_ && lang_bar_button_->is_lang_bar_disabled())
        enable_language_bar(true);
      handle_lang_bar_menu_select(status_.ascii_mode
                                      ? ID_WEASELTRAY_ENABLE_ASCII
                                      : ID_WEASELTRAY_DISABLE_ASCII);
      if (edit_session_context_)
        client_.clear_composition();
      update_language_bar(status_);
    }
  } else if (IsEqualGUID(guid_compartment,
                         GUID_COMPARTMENT_KEYBOARD_INPUTMODE_CONVERSION)) {
    BOOL keyboard_open = is_keyboard_open();
    if (keyboard_open) {
      weasel::response_parser parser(nullptr, nullptr, &status_, nullptr,
                                     &candidate_list_->style());
      (void)client_.get_response_data(std::ref(parser));
      update_language_bar(status_);
    }
  }
  return S_OK;
}
