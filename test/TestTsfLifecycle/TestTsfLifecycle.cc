#include <windows.h>
#include <wil/com.h>
#include <msctf.h>
#include <functional>
#include <map>
#include <limits>
#include <gtest/gtest.h>
#include <filesystem>
#include <iostream>
#include <wil/resource.h>

import weasel.tsf.sink_subscription;

namespace {
constexpr CLSID kTextService{0xa3f4cded,
                             0xb1e9,
                             0x41ee,
                             {0x9c, 0xa6, 0x7b, 0x4d, 0xd, 0xe6, 0xcb, 0xa}};

// A controlled TSF source. It retains advised sinks just like the real host,
// but never connects to the installed input method or opens a real session.
class FakeThreadManager final : public ITfThreadMgr,
                                public ITfSource,
                                public ITfKeystrokeMgr,
                                public ITfLangBarItemMgr,
                                public ITfCompartmentMgr,
                                public ITfCompartment {
 public:
  STDMETHODIMP QueryInterface(REFIID iid, void** object) override {
    if (!object)
      return E_POINTER;
    *object = nullptr;
    if (iid == IID_IUnknown || iid == IID_ITfThreadMgr)
      *object = static_cast<ITfThreadMgr*>(this);
    else if (iid == IID_ITfSource)
      *object = static_cast<ITfSource*>(this);
    else if (extended && iid == IID_ITfKeystrokeMgr)
      *object = static_cast<ITfKeystrokeMgr*>(this);
    else if (extended && iid == IID_ITfLangBarItemMgr)
      *object = static_cast<ITfLangBarItemMgr*>(this);
    else if (extended && iid == IID_ITfCompartmentMgr)
      *object = static_cast<ITfCompartmentMgr*>(this);
    else
      return E_NOINTERFACE;
    AddRef();
    return S_OK;
  }
  STDMETHODIMP_(ULONG) AddRef() override { return ++refs; }
  STDMETHODIMP_(ULONG) Release() override { return --refs; }

  STDMETHODIMP AdviseSink(REFIID iid, IUnknown* sink, DWORD* cookie) override {
    if (iid == failAdvice)
      return E_FAIL;
    *cookie = nextCookie++;
    sinks.emplace(*cookie, wil::com_ptr_nothrow<IUnknown>(sink));
    ++advised;
    if (iid == IID_ITfThreadFocusSink && onThreadFocusAdvice)
      onThreadFocusAdvice();
    if (onAdvise)
      onAdvise();
    return S_OK;
  }
  STDMETHODIMP UnadviseSink(DWORD cookie) override {
    auto found = sinks.find(cookie);
    if (found == sinks.end()) {
      ++invalidUnadvises;
      return E_INVALIDARG;
    }
    auto sink = std::move(found->second);
    sinks.erase(found);
    ++unadvised;
    if (onUnadvise)
      onUnadvise();
    return S_OK;
  }

  STDMETHODIMP Activate(TfClientId*) override { return E_NOTIMPL; }
  STDMETHODIMP Deactivate() override { return E_NOTIMPL; }
  STDMETHODIMP CreateDocumentMgr(ITfDocumentMgr**) override {
    return E_NOTIMPL;
  }
  STDMETHODIMP EnumDocumentMgrs(IEnumTfDocumentMgrs**) override {
    return E_NOTIMPL;
  }
  STDMETHODIMP GetFocus(ITfDocumentMgr** document) override {
    *document = nullptr;
    return S_FALSE;
  }
  STDMETHODIMP SetFocus(ITfDocumentMgr*) override { return E_NOTIMPL; }
  STDMETHODIMP AssociateFocus(HWND,
                              ITfDocumentMgr*,
                              ITfDocumentMgr**) override {
    return E_NOTIMPL;
  }
  STDMETHODIMP IsThreadFocus(BOOL*) override { return E_NOTIMPL; }
  STDMETHODIMP GetFunctionProvider(REFCLSID, ITfFunctionProvider**) override {
    return E_NOTIMPL;
  }
  STDMETHODIMP EnumFunctionProviders(IEnumTfFunctionProviders**) override {
    return E_NOTIMPL;
  }
  STDMETHODIMP GetGlobalCompartment(ITfCompartmentMgr**) override {
    return E_NOTIMPL;
  }

  STDMETHODIMP AdviseKeyEventSink(TfClientId client,
                                  ITfKeyEventSink* sink,
                                  BOOL) override {
    keyClient = client;
    keySink = sink;
    ++keyAdvised;
    return S_OK;
  }
  STDMETHODIMP UnadviseKeyEventSink(TfClientId client) override {
    EXPECT_EQ(client, keyClient);
    EXPECT_TRUE(keySink);
    keySink.reset();
    ++keyUnadvised;
    return S_OK;
  }
  STDMETHODIMP GetForeground(CLSID*) override { return E_NOTIMPL; }
  STDMETHODIMP TestKeyDown(WPARAM, LPARAM, BOOL*) override { return E_NOTIMPL; }
  STDMETHODIMP TestKeyUp(WPARAM, LPARAM, BOOL*) override { return E_NOTIMPL; }
  STDMETHODIMP KeyDown(WPARAM, LPARAM, BOOL*) override { return E_NOTIMPL; }
  STDMETHODIMP KeyUp(WPARAM, LPARAM, BOOL*) override { return E_NOTIMPL; }
  STDMETHODIMP GetPreservedKey(ITfContext*,
                               const TF_PRESERVEDKEY*,
                               GUID*) override {
    return E_NOTIMPL;
  }
  STDMETHODIMP IsPreservedKey(REFGUID, const TF_PRESERVEDKEY*, BOOL*) override {
    return E_NOTIMPL;
  }
  STDMETHODIMP PreserveKey(TfClientId,
                           REFGUID,
                           const TF_PRESERVEDKEY*,
                           const WCHAR*,
                           ULONG) override {
    return E_NOTIMPL;
  }
  STDMETHODIMP UnpreserveKey(REFGUID, const TF_PRESERVEDKEY*) override {
    return E_NOTIMPL;
  }
  STDMETHODIMP SetPreservedKeyDescription(REFGUID,
                                          const WCHAR*,
                                          ULONG) override {
    return E_NOTIMPL;
  }
  STDMETHODIMP GetPreservedKeyDescription(REFGUID, BSTR*) override {
    return E_NOTIMPL;
  }
  STDMETHODIMP SimulatePreservedKey(ITfContext*, REFGUID, BOOL*) override {
    return E_NOTIMPL;
  }

  STDMETHODIMP AddItem(ITfLangBarItem* item) override {
    langBar = item;
    retainedLangBar = item;
    ++barAdded;
    return S_OK;
  }
  STDMETHODIMP RemoveItem(ITfLangBarItem* item) override {
    EXPECT_TRUE(langBar.get() == item);
    langBar.reset();
    ++barRemoved;
    return S_OK;
  }
  STDMETHODIMP EnumItems(IEnumTfLangBarItems**) override { return E_NOTIMPL; }
  STDMETHODIMP GetItem(REFGUID, ITfLangBarItem**) override { return E_NOTIMPL; }
  STDMETHODIMP AdviseItemSink(ITfLangBarItemSink*, DWORD*, REFGUID) override {
    return E_NOTIMPL;
  }
  STDMETHODIMP UnadviseItemSink(DWORD) override { return E_NOTIMPL; }
  STDMETHODIMP GetItemFloatingRect(DWORD, REFGUID, RECT*) override {
    return E_NOTIMPL;
  }
  STDMETHODIMP GetItemsStatus(ULONG, const GUID*, DWORD*) override {
    return E_NOTIMPL;
  }
  STDMETHODIMP GetItemNum(ULONG*) override { return E_NOTIMPL; }
  STDMETHODIMP GetItems(ULONG,
                        ITfLangBarItem**,
                        TF_LANGBARITEMINFO*,
                        DWORD*,
                        ULONG*) override {
    return E_NOTIMPL;
  }
  STDMETHODIMP AdviseItemsSink(ULONG,
                               ITfLangBarItemSink**,
                               const GUID*,
                               DWORD*) override {
    return E_NOTIMPL;
  }
  STDMETHODIMP UnadviseItemsSink(ULONG, DWORD*) override { return E_NOTIMPL; }

  STDMETHODIMP GetCompartment(REFGUID, ITfCompartment** compartment) override {
    *compartment = static_cast<ITfCompartment*>(this);
    AddRef();
    return S_OK;
  }
  STDMETHODIMP ClearCompartment(TfClientId, REFGUID) override {
    return E_NOTIMPL;
  }
  STDMETHODIMP EnumCompartments(IEnumGUID**) override { return E_NOTIMPL; }
  STDMETHODIMP SetValue(TfClientId, const VARIANT*) override {
    ++compartmentWrites;
    return S_OK;
  }
  STDMETHODIMP GetValue(VARIANT* value) override {
    VariantInit(value);
    if (returnUnknownCompartment) {
      // An unexpected owning VARIANT must still release its IUnknown.
      value->vt = VT_UNKNOWN;
      value->punkVal = static_cast<ITfCompartment*>(this);
      AddRef();
    } else {
      value->vt = VT_I4;
      value->lVal = 1;
    }
    return S_OK;
  }

  bool returnUnknownCompartment = false;
  int compartmentWrites = 0;

  bool extended = false;
  TfClientId keyClient{};
  wil::com_ptr_nothrow<ITfKeyEventSink> keySink;
  wil::com_ptr_nothrow<ITfLangBarItem> langBar, retainedLangBar;
  int keyAdvised = 0, keyUnadvised = 0, barAdded = 0, barRemoved = 0;
  std::function<void()> onThreadFocusAdvice;
  ULONG refs = 1;
  DWORD nextCookie = 1;
  int advised = 0, unadvised = 0, invalidUnadvises = 0;
  GUID failAdvice{};
  std::map<DWORD, wil::com_ptr_nothrow<IUnknown>> sinks;
  std::function<void()> onAdvise, onUnadvise;
};

// Capture the real DLL's language-bar menu projection without opening UI.
class CapturedTsfMenu final : public ITfMenu {
 public:
  STDMETHODIMP QueryInterface(REFIID iid, void** object) override {
    if (!object)
      return E_POINTER;
    *object = nullptr;
    if (iid != IID_IUnknown && iid != IID_ITfMenu)
      return E_NOINTERFACE;
    *object = static_cast<ITfMenu*>(this);
    AddRef();
    return S_OK;
  }
  STDMETHODIMP_(ULONG) AddRef() override { return ++refs; }
  STDMETHODIMP_(ULONG) Release() override { return --refs; }
  STDMETHODIMP AddMenuItem(UINT id,
                           DWORD flags,
                           HBITMAP,
                           HBITMAP,
                           const WCHAR* text,
                           ULONG length,
                           ITfMenu**) override {
    if (flags & TF_LBMENUF_SEPARATOR) {
      EXPECT_EQ(text, nullptr);
      EXPECT_EQ(length, 0u);
      ++separators;
    } else {
      EXPECT_NE(text, nullptr);
      EXPECT_GT(length, 0u);
      if (text && length) {
        const std::wstring label(text, length);
        EXPECT_EQ(label.find(L'\0'), std::wstring::npos);
        EXPECT_TRUE(labels.emplace(id, label).second);
      }
    }
    return S_OK;
  }
  ULONG refs = 1;
  unsigned separators = 0;
  std::map<UINT, std::wstring> labels;
};

TEST(TsfLifecycle, Subscriptions) {
  auto apartment = wil::CoInitializeEx(COINIT_APARTMENTTHREADED);
  FakeThreadManager manager;
  auto* source = static_cast<ITfSource*>(&manager);
  tsf_sink_subscription edit, layout;
  EXPECT_EQ(edit.advise(source, IID_ITfTextEditSink, source), S_OK);
  manager.failAdvice = IID_ITfTextLayoutSink;
  EXPECT_EQ(layout.advise(source, IID_ITfTextLayoutSink, source), E_FAIL);
  EXPECT_EQ(layout.reset(), S_OK);
  EXPECT_EQ(manager.advised, 1);
  EXPECT_EQ(manager.unadvised, 0);
  manager.onUnadvise = [&] { EXPECT_EQ(edit.reset(), S_OK); };
  EXPECT_EQ(edit.reset(), S_OK);
  EXPECT_EQ(edit.reset(), S_OK);
  EXPECT_EQ(manager.unadvised, 1);
  EXPECT_EQ(manager.invalidUnadvises, 0);
  EXPECT_EQ(manager.refs, 1u);

  manager.onUnadvise = {};
  manager.failAdvice = IID_ITfTextEditSink;
  EXPECT_EQ(edit.advise(source, IID_ITfTextEditSink, source), E_FAIL);
  EXPECT_EQ(layout.advise(source, IID_ITfTextLayoutSink, source), S_OK);
  EXPECT_EQ(edit.reset(), S_OK);
  EXPECT_EQ(layout.reset(), S_OK);
  EXPECT_EQ(manager.advised, 2);
  EXPECT_EQ(manager.unadvised, 2);
  EXPECT_EQ(manager.refs, 1u);

  manager.failAdvice = GUID{};
  manager.onAdvise = [&] { layout.reset(); };
  EXPECT_EQ(layout.advise(source, IID_ITfTextLayoutSink, source), E_ABORT);
  EXPECT_EQ(manager.advised, 3);
  EXPECT_EQ(manager.unadvised, 3);
  EXPECT_EQ(manager.invalidUnadvises, 0);
  EXPECT_EQ(manager.refs, 1u);

  manager.onAdvise = {};
  EXPECT_EQ(edit.advise(source, IID_ITfThreadMgrEventSink, source), S_OK);
  EXPECT_EQ(layout.advise(source, IID_ITfThreadFocusSink, source), S_OK);
  EXPECT_EQ(manager.sinks.size(), 2u);
  EXPECT_EQ(layout.reset(), S_OK);
  EXPECT_EQ(edit.reset(), S_OK);
  EXPECT_EQ(manager.advised, 5);
  EXPECT_EQ(manager.unadvised, 5);
  EXPECT_EQ(manager.invalidUnadvises, 0);
  EXPECT_EQ(manager.refs, 1u);
}

LONG WINAPI TestExceptionFilter(EXCEPTION_POINTERS*) {
  return EXCEPTION_CONTINUE_SEARCH;
}

// No activation of the installed system input method. The production DLL is
// loaded directly; the class factory and its reference counts are real.
TEST(TsfLifecycle, FactoryAndActivation) {
  auto apartment = wil::CoInitializeEx(COINIT_APARTMENTTHREADED);
  wchar_t executable[MAX_PATH]{};
  GetModuleFileNameW(nullptr, executable, ARRAYSIZE(executable));
  const auto dll =
      std::filesystem::path(executable).parent_path() / L"tsf-under-test.dll";
  const auto previousFilter = SetUnhandledExceptionFilter(TestExceptionFilter);
  const auto restoreFilter =
      wil::scope_exit([&] { SetUnhandledExceptionFilter(previousFilter); });
  wil::unique_hmodule module(LoadLibraryW(dll.c_str()));
  EXPECT_TRUE(SetUnhandledExceptionFilter(TestExceptionFilter) ==
              TestExceptionFilter);
  ASSERT_TRUE(module);
  using Factory = HRESULT(STDAPICALLTYPE*)(REFCLSID, REFIID, void**);
  using CanUnload = HRESULT(STDAPICALLTYPE*)();
  const auto getFactory = reinterpret_cast<Factory>(
      GetProcAddress(module.get(), "DllGetClassObject"));
  const auto canUnload = reinterpret_cast<CanUnload>(
      GetProcAddress(module.get(), "DllCanUnloadNow"));
  ASSERT_TRUE(getFactory && canUnload);
  const auto keepLoadedOnLeak = wil::scope_exit([&] {
    if (canUnload() != S_OK)
      (void)module.release();
  });
  EXPECT_EQ(canUnload(), S_OK);
  // This is the original regression: construction alone used to create a
  // strong service/candidate reference cycle.
  {
    wil::com_ptr_nothrow<IClassFactory> factory;
    EXPECT_EQ(getFactory(kTextService, IID_IClassFactory, factory.put_void()),
              S_OK);
    wil::com_ptr_nothrow<ITfTextInputProcessorEx> service;
    ASSERT_TRUE(factory);
    EXPECT_EQ(factory->CreateInstance(nullptr, IID_ITfTextInputProcessorEx,
                                      service.put_void()),
              S_OK);
    // Exercise the real display-attribute provider and keep a result alive
    // independently of the service. Its COM lifetime must pin the DLL.
    wil::com_ptr_nothrow<ITfDisplayAttributeProvider> provider;
    ASSERT_EQ(service->QueryInterface(provider.put()), S_OK);
    wil::com_ptr_nothrow<IEnumTfDisplayAttributeInfo> attributes;
    ASSERT_EQ(provider->EnumDisplayAttributeInfo(attributes.put()), S_OK);
    wil::com_ptr_nothrow<ITfDisplayAttributeInfo> info;
    ULONG fetched = 0;
    ASSERT_EQ(attributes->Next(1, info.put(), &fetched), S_OK);
    EXPECT_EQ(fetched, 1u);
    GUID guid{};
    ASSERT_EQ(info->GetGUID(&guid), S_OK);
    TF_DISPLAYATTRIBUTE attribute{};
    ASSERT_EQ(info->GetAttributeInfo(&attribute), S_OK);
    EXPECT_EQ(attribute.lsStyle, TF_LS_DOT);
    EXPECT_EQ(attribute.bAttr, TF_ATTR_INPUT);
    wil::com_ptr_nothrow<ITfDisplayAttributeInfo> direct;
    EXPECT_EQ(provider->GetDisplayAttributeInfo(guid, direct.put()), S_OK);
    ASSERT_TRUE(direct);
    wil::com_ptr_nothrow<IEnumTfDisplayAttributeInfo> clone;
    ASSERT_EQ(attributes->Clone(clone.put()), S_OK);
    wil::com_ptr_nothrow<ITfDisplayAttributeInfo> exhausted;
    EXPECT_EQ(clone->Next(1, exhausted.put(), &fetched), S_FALSE);
    EXPECT_EQ(fetched, 0u);
    EXPECT_EQ(clone->Reset(), S_OK);
    EXPECT_EQ(clone->Next(1, exhausted.put(), &fetched), S_OK);
    // Freeze the single-entry enumerator's complete edge contract. A zero
    // request is a no-op; oversized requests return S_FALSE with one result.
    ASSERT_EQ(clone->Reset(), S_OK);
    fetched = 99;
    EXPECT_EQ(clone->Next(0, nullptr, &fetched), S_OK);
    EXPECT_EQ(fetched, 99u);
    EXPECT_EQ(clone->Skip(0), S_OK);
    EXPECT_EQ(clone->Skip(1), S_OK);
    EXPECT_EQ(clone->Skip(0), S_OK);
    EXPECT_EQ(clone->Skip((std::numeric_limits<ULONG>::max)()), S_FALSE);
    ASSERT_EQ(clone->Reset(), S_OK);
    ITfDisplayAttributeInfo* batch[2]{};
    EXPECT_EQ(clone->Next(2, batch, &fetched), S_FALSE);
    wil::com_ptr_nothrow<ITfDisplayAttributeInfo> batch_owner;
    batch_owner.attach(batch[0]);
    ASSERT_TRUE(batch_owner);
    EXPECT_EQ(batch[1], nullptr);
    EXPECT_EQ(fetched, 1u);
    EXPECT_EQ(batch_owner->Reset(), E_NOTIMPL);
    batch_owner.reset();

    attributes.reset();
    clone.reset();
    exhausted.reset();
    direct.reset();
    provider.reset();
    factory.reset();
    service.reset();
    EXPECT_EQ(canUnload(), S_FALSE);
    info.reset();
    EXPECT_EQ(canUnload(), S_OK);
  }
  for (int i = 0; i < 5; ++i) {
    wil::com_ptr_nothrow<IClassFactory> factory;
    EXPECT_EQ(getFactory(kTextService, IID_IClassFactory, factory.put_void()),
              S_OK);
    ASSERT_TRUE(factory);
    wil::com_ptr_nothrow<ITfTextInputProcessorEx> service;
    EXPECT_EQ(factory->CreateInstance(nullptr, IID_ITfTextInputProcessorEx,
                                      service.put_void()),
              S_OK);
    ASSERT_TRUE(service);
    EXPECT_EQ(canUnload(), S_FALSE);
    // Failure after successful ThreadMgr advice must roll back the host's
    // owning reference, and repeating Deactivate must be harmless.
    FakeThreadManager manager;
    EXPECT_EQ(service->ActivateEx(&manager, 123, 0), E_FAIL);
    EXPECT_EQ(manager.advised, 1);
    EXPECT_EQ(manager.unadvised, 1);
    EXPECT_EQ(manager.invalidUnadvises, 0);
    EXPECT_EQ(manager.refs, 1u);
    EXPECT_EQ(service->Deactivate(), S_OK);
    EXPECT_EQ(manager.unadvised, 1);
    // A retained sink called after deactivation must not consume keys.
    wil::com_ptr_nothrow<ITfKeyEventSink> keys;
    EXPECT_EQ(service->QueryInterface(keys.put()), S_OK);
    ASSERT_TRUE(keys);
    BOOL eaten = TRUE;
    EXPECT_EQ(keys->OnTestKeyDown(nullptr, 'A', 0, &eaten), S_OK);
    EXPECT_EQ(eaten, FALSE);
    keys.reset();
    // A fresh activation on the same instance must subscribe independently.
    EXPECT_EQ(service->ActivateEx(&manager, 124, 0), E_FAIL);
    EXPECT_EQ(manager.advised, 2);
    EXPECT_EQ(manager.unadvised, 2);
    EXPECT_EQ(manager.refs, 1u);
    factory.reset();
    EXPECT_EQ(canUnload(), S_FALSE);
    service.reset();
    EXPECT_EQ(canUnload(), S_OK);
  }
  // Fail/re-enter at the last subscription so no real Rime connection can
  // happen. Exercise key, language bar, compartment and thread-focus rollback.
  for (bool reentrant : {false, true}) {
    wil::com_ptr_nothrow<IClassFactory> factory;
    EXPECT_EQ(getFactory(kTextService, IID_IClassFactory, factory.put_void()),
              S_OK);
    wil::com_ptr_nothrow<ITfTextInputProcessorEx> service;
    ASSERT_TRUE(factory);
    EXPECT_EQ(factory->CreateInstance(nullptr, IID_ITfTextInputProcessorEx,
                                      service.put_void()),
              S_OK);
    ASSERT_TRUE(service);
    FakeThreadManager manager;
    manager.extended = true;
    manager.returnUnknownCompartment = reentrant;
    if (reentrant)
      manager.onThreadFocusAdvice = [&] {
        EXPECT_EQ(service->Deactivate(), S_OK);
      };
    else
      manager.failAdvice = IID_ITfThreadFocusSink;

    EXPECT_EQ(service->ActivateEx(&manager, 456, 0), E_FAIL);
    EXPECT_EQ(manager.advised, reentrant ? 4 : 3);
    EXPECT_EQ(manager.unadvised, manager.advised);
    EXPECT_EQ(manager.invalidUnadvises, 0);
    EXPECT_EQ(manager.keyAdvised, 1);
    EXPECT_EQ(manager.keyUnadvised, 1);
    EXPECT_EQ(manager.barAdded, 1);
    EXPECT_EQ(manager.barRemoved, 1);
    if (reentrant)
      EXPECT_GT(manager.compartmentWrites, 0);
    EXPECT_EQ(manager.refs, 1u);
    EXPECT_EQ(service->Deactivate(), S_OK);
    factory.reset();
    service.reset();

    // The host intentionally retains the detached item. It must no longer
    // call the destroyed service, while its module and style remain valid.
    EXPECT_EQ(canUnload(), S_FALSE);
    wil::com_ptr_nothrow<ITfLangBarItemButton> button;
    ASSERT_TRUE(manager.retainedLangBar);
    EXPECT_EQ(manager.retainedLangBar->QueryInterface(button.put()), S_OK);
    if (button) {
      EXPECT_EQ(button->OnMenuSelect(0), S_OK);
      CapturedTsfMenu menu;
      EXPECT_EQ(button->InitMenu(&menu), S_OK);
      EXPECT_GT(menu.separators, 0u);
      EXPECT_GT(menu.labels.size(), 3u);
      EXPECT_EQ(menu.refs, 1u);
      EXPECT_EQ(button->InitMenu(nullptr), E_INVALIDARG);
      BSTR text = nullptr;
      EXPECT_EQ(button->GetText(&text), S_OK);
      EXPECT_TRUE(text != nullptr);
      SysFreeString(text);
      HICON icon = nullptr;
      EXPECT_EQ(button->GetIcon(&icon), S_OK);
      EXPECT_TRUE(icon != nullptr);
    }
    button.reset();
    manager.retainedLangBar.reset();
    EXPECT_EQ(canUnload(), S_OK);
  }
}
}  // namespace
