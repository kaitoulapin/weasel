#include "../../WeaselTSF/stdafx.h"
#include "../../WeaselTSF/TsfSinkSubscription.h"
#include <functional>
#include <map>
#include <boost/detail/lightweight_test.hpp>
#include <filesystem>
#include <iostream>
#include <wil/resource.h>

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
    sinks.emplace(*cookie, com_ptr<IUnknown>(sink));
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
    BOOST_TEST_EQ(client, keyClient);
    BOOST_TEST(keySink);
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
    BOOST_TEST(langBar.get() == item);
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
  STDMETHODIMP SetValue(TfClientId, const VARIANT*) override { return S_OK; }
  STDMETHODIMP GetValue(VARIANT* value) override {
    VariantInit(value);
    value->vt = VT_I4;
    value->lVal = 1;
    return S_OK;
  }

  bool extended = false;
  TfClientId keyClient{};
  com_ptr<ITfKeyEventSink> keySink;
  com_ptr<ITfLangBarItem> langBar, retainedLangBar;
  int keyAdvised = 0, keyUnadvised = 0, barAdded = 0, barRemoved = 0;
  std::function<void()> onThreadFocusAdvice;
  ULONG refs = 1;
  DWORD nextCookie = 1;
  int advised = 0, unadvised = 0, invalidUnadvises = 0;
  GUID failAdvice{};
  std::map<DWORD, com_ptr<IUnknown>> sinks;
  std::function<void()> onAdvise, onUnadvise;
};

void TestSubscriptions() {
  FakeThreadManager manager;
  auto* source = static_cast<ITfSource*>(&manager);
  TsfSinkSubscription edit, layout;
  BOOST_TEST_EQ(edit.advise(source, IID_ITfTextEditSink, source), S_OK);
  manager.failAdvice = IID_ITfTextLayoutSink;
  BOOST_TEST_EQ(layout.advise(source, IID_ITfTextLayoutSink, source), E_FAIL);
  BOOST_TEST_EQ(layout.reset(), S_OK);
  BOOST_TEST_EQ(manager.advised, 1);
  BOOST_TEST_EQ(manager.unadvised, 0);
  manager.onUnadvise = [&] { BOOST_TEST_EQ(edit.reset(), S_OK); };
  BOOST_TEST_EQ(edit.reset(), S_OK);
  BOOST_TEST_EQ(edit.reset(), S_OK);
  BOOST_TEST_EQ(manager.unadvised, 1);
  BOOST_TEST_EQ(manager.invalidUnadvises, 0);
  BOOST_TEST_EQ(manager.refs, 1u);

  manager.onUnadvise = {};
  manager.failAdvice = IID_ITfTextEditSink;
  BOOST_TEST_EQ(edit.advise(source, IID_ITfTextEditSink, source), E_FAIL);
  BOOST_TEST_EQ(layout.advise(source, IID_ITfTextLayoutSink, source), S_OK);
  BOOST_TEST_EQ(edit.reset(), S_OK);
  BOOST_TEST_EQ(layout.reset(), S_OK);
  BOOST_TEST_EQ(manager.advised, 2);
  BOOST_TEST_EQ(manager.unadvised, 2);
  BOOST_TEST_EQ(manager.refs, 1u);

  manager.failAdvice = GUID{};
  manager.onAdvise = [&] { layout.reset(); };
  BOOST_TEST_EQ(layout.advise(source, IID_ITfTextLayoutSink, source), E_ABORT);
  BOOST_TEST_EQ(manager.advised, 3);
  BOOST_TEST_EQ(manager.unadvised, 3);
  BOOST_TEST_EQ(manager.invalidUnadvises, 0);
  BOOST_TEST_EQ(manager.refs, 1u);

  manager.onAdvise = {};
  BOOST_TEST_EQ(edit.advise(source, IID_ITfThreadMgrEventSink, source), S_OK);
  BOOST_TEST_EQ(layout.advise(source, IID_ITfThreadFocusSink, source), S_OK);
  BOOST_TEST_EQ(manager.sinks.size(), 2u);
  BOOST_TEST_EQ(layout.reset(), S_OK);
  BOOST_TEST_EQ(edit.reset(), S_OK);
  BOOST_TEST_EQ(manager.advised, 5);
  BOOST_TEST_EQ(manager.unadvised, 5);
  BOOST_TEST_EQ(manager.invalidUnadvises, 0);
  BOOST_TEST_EQ(manager.refs, 1u);
}

LONG WINAPI TestExceptionFilter(EXCEPTION_POINTERS*) {
  return EXCEPTION_CONTINUE_SEARCH;
}

// No activation of the installed system input method. The production DLL is
// loaded directly; the class factory and its reference counts are real.
void TestFactory() {
  wchar_t executable[MAX_PATH]{};
  GetModuleFileNameW(nullptr, executable, ARRAYSIZE(executable));
  const auto dll =
      std::filesystem::path(executable).parent_path() / L"tsf-under-test.dll";
  const auto previousFilter = SetUnhandledExceptionFilter(TestExceptionFilter);
  const auto restoreFilter =
      wil::scope_exit([&] { SetUnhandledExceptionFilter(previousFilter); });
  wil::unique_hmodule module(LoadLibraryW(dll.c_str()));
  BOOST_TEST(SetUnhandledExceptionFilter(TestExceptionFilter) ==
             TestExceptionFilter);
  BOOST_TEST(module);
  if (!module)
    return;
  using Factory = HRESULT(STDAPICALLTYPE*)(REFCLSID, REFIID, void**);
  using CanUnload = HRESULT(STDAPICALLTYPE*)();
  const auto getFactory = reinterpret_cast<Factory>(
      GetProcAddress(module.get(), "DllGetClassObject"));
  const auto canUnload = reinterpret_cast<CanUnload>(
      GetProcAddress(module.get(), "DllCanUnloadNow"));
  BOOST_TEST(getFactory && canUnload);
  if (!getFactory || !canUnload)
    return;
  BOOST_TEST_EQ(canUnload(), S_OK);
  // This is the original regression: construction alone used to create a
  // strong service/candidate reference cycle.
  {
    com_ptr<IClassFactory> factory;
    BOOST_TEST_EQ(
        getFactory(kTextService, IID_IClassFactory, factory.put_void()), S_OK);
    com_ptr<ITfTextInputProcessorEx> service;
    if (!factory)
      return;
    BOOST_TEST_EQ(factory->CreateInstance(nullptr, IID_ITfTextInputProcessorEx,
                                          service.put_void()),
                  S_OK);
    factory.reset();
    service.reset();
    BOOST_TEST_EQ(canUnload(), S_OK);
  }
  for (int i = 0; i < 5; ++i) {
    com_ptr<IClassFactory> factory;
    BOOST_TEST_EQ(
        getFactory(kTextService, IID_IClassFactory, factory.put_void()), S_OK);
    if (!factory)
      return;
    com_ptr<ITfTextInputProcessorEx> service;
    BOOST_TEST_EQ(factory->CreateInstance(nullptr, IID_ITfTextInputProcessorEx,
                                          service.put_void()),
                  S_OK);
    if (!service)
      return;
    BOOST_TEST_EQ(canUnload(), S_FALSE);
    // Failure after successful ThreadMgr advice must roll back the host's
    // owning reference, and repeating Deactivate must be harmless.
    FakeThreadManager manager;
    BOOST_TEST_EQ(service->ActivateEx(&manager, 123, 0), E_FAIL);
    BOOST_TEST_EQ(manager.advised, 1);
    BOOST_TEST_EQ(manager.unadvised, 1);
    BOOST_TEST_EQ(manager.invalidUnadvises, 0);
    BOOST_TEST_EQ(manager.refs, 1u);
    BOOST_TEST_EQ(service->Deactivate(), S_OK);
    BOOST_TEST_EQ(manager.unadvised, 1);
    // A retained sink called after deactivation must not consume keys.
    com_ptr<ITfKeyEventSink> keys;
    BOOST_TEST_EQ(service->QueryInterface(keys.put()), S_OK);
    BOOL eaten = TRUE;
    BOOST_TEST_EQ(keys->OnTestKeyDown(nullptr, 'A', 0, &eaten), S_OK);
    BOOST_TEST_EQ(eaten, FALSE);
    keys.reset();
    // A fresh activation on the same instance must subscribe independently.
    BOOST_TEST_EQ(service->ActivateEx(&manager, 124, 0), E_FAIL);
    BOOST_TEST_EQ(manager.advised, 2);
    BOOST_TEST_EQ(manager.unadvised, 2);
    BOOST_TEST_EQ(manager.refs, 1u);
    factory.reset();
    BOOST_TEST_EQ(canUnload(), S_FALSE);
    service.reset();
    BOOST_TEST_EQ(canUnload(), S_OK);
  }
  // Fail/re-enter at the last subscription so no real Rime connection can
  // happen. Exercise key, language bar, compartment and thread-focus rollback.
  for (bool reentrant : {false, true}) {
    com_ptr<IClassFactory> factory;
    BOOST_TEST_EQ(
        getFactory(kTextService, IID_IClassFactory, factory.put_void()), S_OK);
    com_ptr<ITfTextInputProcessorEx> service;
    if (!factory)
      return;
    BOOST_TEST_EQ(factory->CreateInstance(nullptr, IID_ITfTextInputProcessorEx,
                                          service.put_void()),
                  S_OK);
    if (!service)
      return;
    FakeThreadManager manager;
    manager.extended = true;
    if (reentrant)
      manager.onThreadFocusAdvice = [&] {
        BOOST_TEST_EQ(service->Deactivate(), S_OK);
      };
    else
      manager.failAdvice = IID_ITfThreadFocusSink;

    BOOST_TEST_EQ(service->ActivateEx(&manager, 456, 0), E_FAIL);
    BOOST_TEST_EQ(manager.advised, reentrant ? 4 : 3);
    BOOST_TEST_EQ(manager.unadvised, manager.advised);
    BOOST_TEST_EQ(manager.invalidUnadvises, 0);
    BOOST_TEST_EQ(manager.keyAdvised, 1);
    BOOST_TEST_EQ(manager.keyUnadvised, 1);
    BOOST_TEST_EQ(manager.barAdded, 1);
    BOOST_TEST_EQ(manager.barRemoved, 1);
    BOOST_TEST_EQ(manager.refs, 1u);
    BOOST_TEST_EQ(service->Deactivate(), S_OK);
    factory.reset();
    service.reset();

    // The host intentionally retains the detached item. It must no longer
    // call the destroyed service, while its module and style remain valid.
    BOOST_TEST_EQ(canUnload(), S_FALSE);
    com_ptr<ITfLangBarItemButton> button;
    BOOST_TEST_EQ(manager.retainedLangBar->QueryInterface(button.put()), S_OK);
    if (button) {
      BOOST_TEST_EQ(button->OnMenuSelect(0), S_OK);
      BSTR text = nullptr;
      BOOST_TEST_EQ(button->GetText(&text), S_OK);
      BOOST_TEST(text != nullptr);
      SysFreeString(text);
      HICON icon = nullptr;
      BOOST_TEST_EQ(button->GetIcon(&icon), S_OK);
      BOOST_TEST(icon != nullptr);
    }
    button.reset();
    manager.retainedLangBar.reset();
    BOOST_TEST_EQ(canUnload(), S_OK);
  }
  // Don't forcibly unload a module if a regression has leaked COM objects.
  if (canUnload() != S_OK)
    (void)module.release();
}
}  // namespace

int main() {
  const HRESULT hr = CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED);
  if (FAILED(hr))
    return 1;
  wil::unique_couninitialize_call apartment;
  TestSubscriptions();
  TestFactory();
  return boost::report_errors();
}
