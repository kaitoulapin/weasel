#pragma once

#include <windows.h>
#include <msctf.h>
#include <wil/com.h>
#include <utility>

// An advice cookie is valid only on the exact source that issued it. Reset
// state before calling into TSF, since UnadviseSink may re-enter the service.
class TsfSinkSubscription {
 public:
  TsfSinkSubscription() = default;
  TsfSinkSubscription(const TsfSinkSubscription&) = delete;
  TsfSinkSubscription& operator=(const TsfSinkSubscription&) = delete;
  ~TsfSinkSubscription() { reset(); }

  HRESULT advise(IUnknown* object, REFIID iid, IUnknown* sink) {
    reset();
    if (!object || !sink)
      return E_INVALIDARG;
    const auto generation = _generation;
    wil::com_ptr_nothrow<ITfSource> source;
    HRESULT hr = object->QueryInterface(source.put());
    if (FAILED(hr))
      return hr;
    DWORD cookie = TF_INVALID_COOKIE;
    hr = source->AdviseSink(iid, sink, &cookie);
    if (FAILED(hr))
      return hr;
    if (cookie == TF_INVALID_COOKIE)
      return E_FAIL;
    if (generation != _generation) {
      source->UnadviseSink(cookie);
      return E_ABORT;
    }
    _source = std::move(source);
    _cookie = cookie;
    return S_OK;
  }

  HRESULT reset() noexcept {
    ++_generation;
    auto source = std::move(_source);
    const auto cookie = std::exchange(_cookie, TF_INVALID_COOKIE);
    return source ? source->UnadviseSink(cookie) : S_OK;
  }

 private:
  wil::com_ptr_nothrow<ITfSource> _source;
  DWORD _cookie = TF_INVALID_COOKIE;
  unsigned long long _generation = 0;
};
