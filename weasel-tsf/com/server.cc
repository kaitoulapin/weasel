#include "../com/globals.h"
#include <ipc/model.h>
#include "../diagnostics/composition_trace.h"
#include <windows.h>
#include <msctf.h>
#include <wil/com.h>
#include <objbase.h>
#include <olectl.h>
#include "globals.h"

import weasel.tsf;

import weasel.tsf.registration;

import std;

class tsf_class_factory final : public IClassFactory {
 public:
  // IUnknown methods
  STDMETHODIMP QueryInterface(REFIID riid, void** object) override;
  STDMETHODIMP_(ULONG) AddRef() override;
  STDMETHODIMP_(ULONG) Release() override;

  // IClassFactory methods
  STDMETHODIMP CreateInstance(IUnknown* outer,
                              REFIID riid,
                              void** object) override;
  STDMETHODIMP LockServer(BOOL lock_server) override;

 private:
  tsf_class_factory() = default;
  tsf_class_factory(const tsf_class_factory&) = delete;
  tsf_class_factory& operator=(const tsf_class_factory&) = delete;
  tsf_class_factory(tsf_class_factory&&) = delete;
  tsf_class_factory& operator=(tsf_class_factory&&) = delete;

 protected:
  // IClassFactory is a process-local static COM object, never delete through
  // its ABI.
  ~tsf_class_factory() = default;

 public:
  static tsf_class_factory& instance() noexcept {
    static tsf_class_factory factory;
    return factory;
  }
};

STDMETHODIMP tsf_class_factory::QueryInterface(REFIID riid, void** object) {
  if (!object)
    return E_POINTER;
  if (IsEqualIID(riid, IID_IClassFactory) || IsEqualIID(riid, IID_IUnknown)) {
    *object = this;
    dll_add_ref();
    return NOERROR;
  }
  *object = nullptr;
  return E_NOINTERFACE;
}

STDMETHODIMP_(ULONG) tsf_class_factory::AddRef() {
  dll_add_ref();
  return dll_ref_count() + 1;
}

STDMETHODIMP_(ULONG) tsf_class_factory::Release() {
  dll_release();
  return dll_ref_count() + 1;
}

STDMETHODIMP tsf_class_factory::CreateInstance(IUnknown* outer,
                                               REFIID riid,
                                               void** object) {
  if (object == nullptr)
    return E_INVALIDARG;
  *object = nullptr;
  if (outer != nullptr)
    return CLASS_E_NOAGGREGATION;
  try {
    wil::com_ptr_nothrow<tsf_service> service;
    // attach adopts the newly created COM reference until QueryInterface
    // returns.
    //
    // NOLINTNEXTLINE(cppcoreguidelines-owning-memory)
    service.attach(new tsf_service());
    return service->QueryInterface(riid, object);
  } catch (const std::bad_alloc&) {
    return E_OUTOFMEMORY;
  } catch (...) {
    return E_FAIL;
  }
}

STDMETHODIMP tsf_class_factory::LockServer(BOOL lock_server) {
  if (lock_server)
    dll_add_ref();
  else
    dll_release();
  return S_OK;
}

STDAPI DllGetClassObject(REFCLSID class_id, REFIID riid, void** object) {
  if (!object)
    return E_POINTER;
  *object = nullptr;
  if (!IsEqualCLSID(class_id, text_service_clsid))
    return CLASS_E_CLASSNOTAVAILABLE;
  if (!IsEqualIID(riid, IID_IClassFactory) && !IsEqualIID(riid, IID_IUnknown))
    return CLASS_E_CLASSNOTAVAILABLE;
  return tsf_class_factory::instance().QueryInterface(riid, object);
}

STDAPI DllCanUnloadNow() {
  if (dll_ref_count() >= 0)
    return S_FALSE;
  return S_OK;
}

STDAPI DllRegisterServer() {
  try {
    if (register_server() && register_profiles() && register_categories())
      return S_OK;
  } catch (const std::bad_alloc&) {
    DllUnregisterServer();
    return E_OUTOFMEMORY;
  } catch (...) {
    DllUnregisterServer();
    return E_FAIL;
  }
  DllUnregisterServer();
  return E_FAIL;
}

STDAPI DllUnregisterServer() {
  // Never allow a C++ exception from string or path operations to escape COM.
  try {
    unregister_profiles();
    unregister_categories();
    unregister_server();
    return S_OK;
  } catch (const std::bad_alloc&) {
    return E_OUTOFMEMORY;
  } catch (...) {
    return E_FAIL;
  }
}
