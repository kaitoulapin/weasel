#include "../../WeaselTSF/stdafx.h"
#include <boost/detail/lightweight_test.hpp>

namespace {

// A COM object with a separately observed reference count. Keep the mock on
// the stack so the test can detect accidental extra releases or references.
class RefProbe final : public IUnknown {
 public:
  ULONG refs = 1;

  HRESULT STDMETHODCALLTYPE QueryInterface(REFIID iid, void** out) override {
    if (!out)
      return E_POINTER;
    *out = nullptr;
    if (iid != IID_IUnknown)
      return E_NOINTERFACE;
    *out = static_cast<IUnknown*>(this);
    AddRef();
    return S_OK;
  }
  ULONG STDMETHODCALLTYPE AddRef() override { return ++refs; }
  ULONG STDMETHODCALLTYPE Release() override {
    BOOST_TEST(refs != 0);
    return --refs;
  }
};

}  // namespace

void test_com_ownership() {
  RefProbe object;
  {
    com_ptr<IUnknown> owner;
    owner.attach(&object);
    BOOST_TEST_EQ(object.refs, 1UL);
    {
      com_ptr<IUnknown> copy = owner;
      BOOST_TEST_EQ(object.refs, 2UL);
      com_ptr<IUnknown> moved = std::move(copy);
      BOOST_TEST(!copy);
      BOOST_TEST_EQ(object.refs, 2UL);
      BOOST_TEST_EQ(owner->QueryInterface(IID_IUnknown, moved.put_void()),
                    S_OK);
      BOOST_TEST_EQ(object.refs, 2UL);
      BOOST_TEST_EQ(owner->QueryInterface(IID_IClassFactory, moved.put_void()),
                    E_NOINTERFACE);
      BOOST_TEST(!moved);
      BOOST_TEST_EQ(object.refs, 1UL);
    }
    BOOST_TEST_EQ(owner.get(), static_cast<IUnknown*>(&object));
  }
  BOOST_TEST_EQ(object.refs, 0UL);
}
