#include "../../WeaselTSF/stdafx.h"
#include <gtest/gtest.h>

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
    EXPECT_TRUE(refs != 0);
    return --refs;
  }
};

}  // namespace

TEST(ComOwnership, CopyMoveAndQueryInterface) {
  RefProbe object;
  {
    com_ptr<IUnknown> owner;
    owner.attach(&object);
    EXPECT_EQ(object.refs, 1UL);
    {
      com_ptr<IUnknown> copy = owner;
      EXPECT_EQ(object.refs, 2UL);
      com_ptr<IUnknown> moved = std::move(copy);
      EXPECT_TRUE(!copy);
      EXPECT_EQ(object.refs, 2UL);
      EXPECT_EQ(owner->QueryInterface(IID_IUnknown, moved.put_void()), S_OK);
      EXPECT_EQ(object.refs, 2UL);
      EXPECT_EQ(owner->QueryInterface(IID_IClassFactory, moved.put_void()),
                E_NOINTERFACE);
      EXPECT_TRUE(!moved);
      EXPECT_EQ(object.refs, 1UL);
    }
    EXPECT_EQ(owner.get(), static_cast<IUnknown*>(&object));
  }
  EXPECT_EQ(object.refs, 0UL);
}
