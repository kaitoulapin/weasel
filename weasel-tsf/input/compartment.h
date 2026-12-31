#pragma once
#include <windows.h>
#include <wil/com.h>
#include <functional>
#include <msctf.h>
#include "../com/globals.h"

import weasel.tsf.sink_subscription;

class CCompartmentEventSink : public ITfCompartmentEventSink {
 public:
  using Callback = std::function<HRESULT(REFGUID guidCompartment)>;
  CCompartmentEventSink(Callback callback)
      : _callback(std::move(callback)), _refCount(1) {}
  ~CCompartmentEventSink() = default;

  // IUnknown
  STDMETHODIMP QueryInterface(REFIID riid, _Outptr_ void** ppvObj);
  STDMETHODIMP_(ULONG) AddRef(void);
  STDMETHODIMP_(ULONG) Release(void);

  // ITfCompartmentEventSink
  STDMETHODIMP OnChange(_In_ REFGUID guid);

  // function
  HRESULT _Advise(_In_ wil::com_ptr_nothrow<IUnknown> punk,
                  _In_ REFGUID guidCompartment);
  HRESULT _Unadvise();

 private:
  TsfModuleReference _module;
  TsfSinkSubscription _subscription;
  Callback _callback;

  LONG _refCount;
};
