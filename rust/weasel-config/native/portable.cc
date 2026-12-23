#include <windows.h>
#include <exdisp.h>
#include <shlobj.h>
#include <shldisp.h>
#include <oleauto.h>
#include <wil/com.h>
#include <wil/resource.h>
#include <filesystem>
#include <string>
#include <vector>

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

std::vector<BYTE> token_user(HANDLE token) {
  DWORD size = 0;
  GetTokenInformation(token, TokenUser, nullptr, 0, &size);
  if (!size)
    return {};
  std::vector<BYTE> data(size);
  if (!GetTokenInformation(token, TokenUser, data.data(), size, &size))
    return {};
  return data;
}

// 0: same user, ordinary desktop; 1: same user, elevated desktop;
// -1: query failed; -2: different user.
int desktop_state(HANDLE shell) {
  wil::unique_handle current;
  if (!OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, current.put()))
    return -1;
  const auto ours = token_user(current.get());
  const auto theirs = token_user(shell);
  if (ours.empty() || theirs.empty())
    return -1;
  if (!EqualSid(reinterpret_cast<const TOKEN_USER*>(ours.data())->User.Sid,
                reinterpret_cast<const TOKEN_USER*>(theirs.data())->User.Sid))
    return -2;
  TOKEN_ELEVATION elevation{};
  DWORD size = 0;
  if (!GetTokenInformation(shell, TokenElevation, &elevation, sizeof(elevation),
                           &size))
    return -1;
  return elevation.TokenIsElevated ? 1 : 0;
}
}  // namespace

extern "C" int weasel_portable_desktop_state() noexcept {
  try {
    if (!GetShellWindow())
      return -3;  // No desktop shell (e.g. a non-interactive session).
    const auto shell = desktop_token(TOKEN_QUERY);
    return shell ? desktop_state(shell.get()) : -1;
  } catch (...) {
    return -1;
  }
}

// Ask the actual desktop Explorer to launch the fixed sibling executable.
// Unlike copying a process token, this uses the supported shell broker and
// needs no access to the shell's token beyond the read-only identity check.
extern "C" HRESULT weasel_portable_start_server(const wchar_t* root) noexcept {
  try {
    const auto shell = desktop_token(TOKEN_QUERY);
    if (!shell || desktop_state(shell.get()) != 0)
      return E_ACCESSDENIED;

    const HRESULT initialized =
        CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED);
    if (FAILED(initialized))
      return initialized;
    wil::unique_couninitialize_call apartment;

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
    wil::unique_bstr directory{SysAllocString(root)};
    if (!file || !directory)
      return E_OUTOFMEMORY;
    VARIANT workdir{};
    workdir.vt = VT_BSTR;
    workdir.bstrVal = directory.get();
    VARIANT show{};
    show.vt = VT_I4;
    show.lVal = SW_SHOWNORMAL;
    // The borrowed BSTRs remain alive for the whole COM call.
    return dispatch->ShellExecute(file.get(), empty, workdir, empty, show);
  } catch (...) {
    return E_FAIL;
  }
}
