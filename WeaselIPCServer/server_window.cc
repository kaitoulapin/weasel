module;
#include <windows.h>
#include <WeaselIPC.h>

module weasel.ipc.server;
import std;

namespace weasel {

HWND server_impl::create_message_window(const wchar_t* class_name) {
  if (window_)
    return window_;
  // Preserve the previous ATL window class, styles and top-level ownership.
  const HINSTANCE module = ::GetModuleHandleW(nullptr);
  WNDCLASSEXW cls{};
  cls.cbSize = sizeof(cls);
  cls.style = CS_HREDRAW | CS_VREDRAW | CS_DBLCLKS;
  cls.lpfnWndProc = &window_proc;
  cls.hInstance = module;
  cls.hCursor = ::LoadCursorW(nullptr, IDC_ARROW);
  // Win32 class backgrounds can be encoded as a COLOR_* + 1 HBRUSH.
  // NOLINTNEXTLINE(cppcoreguidelines-pro-type-reinterpret-cast)
  cls.hbrBackground = reinterpret_cast<HBRUSH>(COLOR_WINDOW + 1);
  cls.lpszClassName = class_name;
  if (!::RegisterClassExW(&cls)) {
    if (::GetLastError() != ERROR_CLASS_ALREADY_EXISTS)
      return nullptr;
    WNDCLASSEXW existing{};
    existing.cbSize = sizeof(existing);
    if (!::GetClassInfoExW(module, class_name, &existing) ||
        existing.lpfnWndProc != &window_proc) {
      ::SetLastError(ERROR_CLASS_ALREADY_EXISTS);
      return nullptr;
    }
  }
  const HWND hwnd =
      ::CreateWindowExW(WS_EX_TRANSPARENT, class_name, class_name, WS_DISABLED,
                        CW_USEDEFAULT, CW_USEDEFAULT, CW_USEDEFAULT,
                        CW_USEDEFAULT, nullptr, nullptr, module, this);
  if (!hwnd)
    window_ = nullptr;
  return hwnd;
}

LRESULT CALLBACK server_impl::window_proc(HWND hwnd,
                                          UINT message,
                                          WPARAM wparam,
                                          LPARAM lparam) {
  // GWLP_USERDATA stores the non-owning C++ object pointer as a LONG_PTR.
  auto* self =
      // NOLINTNEXTLINE(cppcoreguidelines-pro-type-reinterpret-cast)
      reinterpret_cast<server_impl*>(::GetWindowLongPtrW(hwnd, GWLP_USERDATA));
  if (message == WM_NCCREATE) {
    // WM_NCCREATE supplies a CREATESTRUCTW pointer in LPARAM.
    // NOLINTNEXTLINE(cppcoreguidelines-pro-type-reinterpret-cast)
    const auto* create = reinterpret_cast<const CREATESTRUCTW*>(lparam);
    self = static_cast<server_impl*>(create->lpCreateParams);
    if (!self)
      return FALSE;
    ::SetLastError(ERROR_SUCCESS);
    // NOLINTNEXTLINE(cppcoreguidelines-pro-type-reinterpret-cast)
    const auto cookie = reinterpret_cast<LONG_PTR>(self);
    if (!::SetWindowLongPtrW(hwnd, GWLP_USERDATA, cookie) &&
        ::GetLastError() != ERROR_SUCCESS)
      return FALSE;
    self->window_ = hwnd;
  }
  if (!self)
    return ::DefWindowProcW(hwnd, message, wparam, lparam);
  if (message == WM_NCDESTROY) {
    ::SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
    self->window_ = nullptr;
    return ::DefWindowProcW(hwnd, message, wparam, lparam);
  }
  return self->dispatch_message(hwnd, message, wparam, lparam);
}

LRESULT server_impl::dispatch_message(HWND hwnd,
                                      UINT message,
                                      WPARAM wparam,
                                      LPARAM lparam) {
  BOOL handled = TRUE;
  LRESULT result = 0;
  switch (message) {
    case WM_CREATE:
      try {
        result = on_create(message, wparam, lparam, handled);
      } catch (...) {
        return -1;
      }
      break;
    case WM_DESTROY:
      result = on_destroy(message, wparam, lparam, handled);
      break;
    case WM_CLOSE:
      result = on_close(message, wparam, lparam, handled);
      break;
    case WM_QUERYENDSESSION:
      result = on_query_end_system_session(message, wparam, lparam, handled);
      break;
    case WM_ENDSESSION:
      result = on_end_system_session(message, wparam, lparam, handled);
      break;
    case WM_DWMCOLORIZATIONCOLORCHANGED:
    case WM_SETTINGCHANGE:
    case WM_SYSCOLORCHANGE:
    case WM_WEASEL_SERVICE_NOTIFY + 1:
    case WM_TIMER:
      result = on_color_change(message, wparam, lparam, handled);
      break;
    case WM_COMMAND:
      result = on_command(message, wparam, lparam, handled);
      break;
    case WM_WEASEL_SERVICE_NOTIFY:
      result = on_service_notify(message, wparam, lparam, handled);
      break;
    default:
      handled = FALSE;
      break;
  }
  return handled ? result : ::DefWindowProcW(hwnd, message, wparam, lparam);
}

}  // namespace weasel
