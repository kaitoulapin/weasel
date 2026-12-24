#include "setup.h"
#include <exdisp.h>
#include <shlobj.h>
#include <shldisp.h>
#include <oleauto.h>
#include <wil/com.h>
#include <wil/resource.h>
#include <wil/token_helpers.h>

import std;

namespace {
// Read the owner of the actual desktop shell, not an arbitrary explorer.exe
// (which could belong to another session or another account).
wil::unique_handle desktop_token(DWORD access) {
  DWORD pid = 0;
  GetWindowThreadProcessId(GetShellWindow(), &pid);
  if (!pid)
    return {};
  wil::unique_handle process{
      OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, pid)};
  wil::unique_handle token;
  if (!process || !OpenProcessToken(process.get(), access, token.put()))
    return {};
  return token;
}

// 0: same user, ordinary desktop; 1: same user, elevated desktop;
// -1: query failed; -2: different user.
enum class desktop_status : int {
  query_failed = -1,
  different_user = -2,
  no_shell = -3,
  ordinary = 0,
  elevated = 1
};

desktop_status desktop_state(HANDLE shell) {
  wil::unique_handle current;
  if (!OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, current.put()))
    return desktop_status::query_failed;
  wil::unique_tokeninfo_ptr<TOKEN_USER> ours;
  wil::unique_tokeninfo_ptr<TOKEN_USER> theirs;
  if (FAILED(wil::get_token_information_nothrow(ours, current.get())) ||
      FAILED(wil::get_token_information_nothrow(theirs, shell)))
    return desktop_status::query_failed;
  if (!EqualSid(ours->User.Sid, theirs->User.Sid))
    return desktop_status::different_user;
  TOKEN_ELEVATION elevation{};
  DWORD size = 0;
  if (!GetTokenInformation(shell, TokenElevation, &elevation, sizeof(elevation),
                           &size))
    return desktop_status::query_failed;
  return elevation.TokenIsElevated ? desktop_status::elevated
                                   : desktop_status::ordinary;
}
}  // namespace

std::int32_t weasel::native_setup::desktop_status_code() noexcept {
  try {
    if (!GetShellWindow())
      return static_cast<int>(
          desktop_status::no_shell);  // Non-interactive session.
    const auto shell = desktop_token(TOKEN_QUERY);
    return static_cast<int>(shell ? desktop_state(shell.get())
                                  : desktop_status::query_failed);
  } catch (...) {
    return static_cast<int>(desktop_status::query_failed);
  }
}

// Ask the actual desktop Explorer to launch the fixed sibling executable.
// Unlike copying a process token, this uses the supported shell broker and
// needs no access to the shell's token beyond the read-only identity check.
std::int32_t weasel::native_setup::start_desktop_server(
    rust::Slice<const std::uint16_t> path) noexcept {
  if (path.empty())
    return E_INVALIDARG;
  try {
    const std::wstring root(path.begin(), path.end());
    if (root.contains(L'\0'))
      return E_INVALIDARG;
    const auto shell = desktop_token(TOKEN_QUERY);
    if (!shell || desktop_state(shell.get()) != desktop_status::ordinary)
      return E_ACCESSDENIED;

    const HRESULT initialized =
        CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED);
    if (FAILED(initialized))
      return initialized;
    const wil::unique_couninitialize_call apartment{true};

    wil::com_ptr_nothrow<IShellWindows> windows;
    RETURN_IF_FAILED(CoCreateInstance(CLSID_ShellWindows, nullptr,
                                      CLSCTX_LOCAL_SERVER,
                                      IID_PPV_ARGS(windows.put())));
    VARIANT empty{};
    LONG hwnd = 0;
    wil::com_ptr_nothrow<IDispatch> desktop;
    RETURN_IF_FAILED(windows->FindWindowSW(&empty, &empty, SWC_DESKTOP, &hwnd,
                                           SWFO_NEEDDISPATCH, desktop.put()));
    if (!desktop)
      return E_FAIL;

    wil::com_ptr_nothrow<IServiceProvider> provider;
    RETURN_IF_FAILED(desktop->QueryInterface(IID_PPV_ARGS(provider.put())));
    wil::com_ptr_nothrow<IShellBrowser> browser;
    RETURN_IF_FAILED(provider->QueryService(SID_STopLevelBrowser,
                                            IID_PPV_ARGS(browser.put())));
    wil::com_ptr_nothrow<IShellView> view;
    RETURN_IF_FAILED(browser->QueryActiveShellView(view.put()));
    wil::com_ptr_nothrow<IDispatch> background;
    RETURN_IF_FAILED(
        view->GetItemObject(SVGIO_BACKGROUND, IID_PPV_ARGS(background.put())));
    wil::com_ptr_nothrow<IShellFolderViewDual> folder;
    RETURN_IF_FAILED(background->QueryInterface(IID_PPV_ARGS(folder.put())));
    wil::com_ptr_nothrow<IDispatch> application;
    RETURN_IF_FAILED(folder->get_Application(application.put()));
    wil::com_ptr_nothrow<IShellDispatch2> dispatch;
    RETURN_IF_FAILED(application->QueryInterface(IID_PPV_ARGS(dispatch.put())));

    const auto executable = std::filesystem::path(root) / L"WeaselServer.exe";
    wil::unique_bstr file{SysAllocString(executable.c_str())};
    wil::unique_bstr directory{SysAllocString(root.c_str())};
    if (!file || !directory)
      return E_OUTOFMEMORY;
    VARIANT workdir{};
    VARIANT show{};
    // COM VARIANT is an ABI-defined discriminated union; the tag is set first.
    // NOLINTBEGIN(cppcoreguidelines-pro-type-union-access)
    workdir.vt = VT_BSTR;
    workdir.bstrVal = directory.get();
    show.vt = VT_I4;
    show.lVal = SW_SHOWNORMAL;
    // NOLINTEND(cppcoreguidelines-pro-type-union-access)
    // The borrowed BSTRs remain alive for the whole COM call.
    return dispatch->ShellExecute(file.get(), empty, workdir, empty, show);
  } catch (...) {
    return E_FAIL;
  }
}
