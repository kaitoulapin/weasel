#include <windows.h>
#include <atlbase.h>
#include <atlwin.h>
#include <wil/resource.h>
#include <boost/detail/lightweight_test.hpp>
#include <WeaselMessageLoop.h>
#include <thread>
#include <cstdlib>

namespace {

class LoopProbe : public ATL::CWindowImpl<LoopProbe> {
 public:
  DECLARE_WND_CLASS(L"WeaselNativeMessageLoopTest")
  BEGIN_MSG_MAP(LoopProbe)
  MESSAGE_HANDLER(WM_APP + 1, OnProbe)
  END_MSG_MAP()

  bool dispatched = false;

  LRESULT OnProbe(UINT, WPARAM value, LPARAM, BOOL&) {
    dispatched = true;
    ::PostQuitMessage(static_cast<int>(value));
    return 0;
  }
};

}  // namespace

void test_native_message_loop() {
  auto com = wil::CoInitializeEx(COINIT_APARTMENTTHREADED);
  LoopProbe window;
  // ATL's window singleton is initialized without a WTL application module.
  const HWND hwnd = window.Create(HWND_MESSAGE);
  BOOST_TEST(hwnd != nullptr);
  if (!hwnd)
    return;
  auto cleanup = wil::scope_exit([&] { window.DestroyWindow(); });
  wil::unique_handle done(::CreateEventW(nullptr, TRUE, FALSE, nullptr));
  BOOST_TEST(static_cast<bool>(done));
  if (!done)
    return;
  std::jthread notifier([hwnd, event = done.get()] {
    if (!::PostMessageW(hwnd, WM_APP + 1, 37, 0) ||
        ::WaitForSingleObject(event, 5000) != WAIT_OBJECT_0)
      std::abort();
  });
  auto signal = wil::scope_exit([&] { ::SetEvent(done.get()); });
  BOOST_TEST_EQ(37, weasel::RunMessageLoop());
  BOOST_TEST(window.dispatched);
}
