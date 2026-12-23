#include <windows.h>
#include "WeaselServerImpl.h"

import std;

namespace weasel {

HWND ServerImpl::CreateMessageWindow(const wchar_t* class_name) {
  if (m_hWnd)
    return m_hWnd;
  // Preserve the previous ATL window class, styles and top-level ownership.
  const HINSTANCE module = ::GetModuleHandleW(nullptr);
  WNDCLASSEXW cls{};
  cls.cbSize = sizeof(cls);
  cls.style = CS_HREDRAW | CS_VREDRAW | CS_DBLCLKS;
  cls.lpfnWndProc = &WindowProc;
  cls.hInstance = module;
  cls.hCursor = ::LoadCursorW(nullptr, IDC_ARROW);
  cls.hbrBackground = reinterpret_cast<HBRUSH>(COLOR_WINDOW + 1);
  cls.lpszClassName = class_name;
  if (!::RegisterClassExW(&cls)) {
    if (::GetLastError() != ERROR_CLASS_ALREADY_EXISTS)
      return nullptr;
    WNDCLASSEXW existing{};
    existing.cbSize = sizeof(existing);
    if (!::GetClassInfoExW(module, class_name, &existing) ||
        existing.lpfnWndProc != &WindowProc) {
      ::SetLastError(ERROR_CLASS_ALREADY_EXISTS);
      return nullptr;
    }
  }
  const HWND hwnd =
      ::CreateWindowExW(WS_EX_TRANSPARENT, class_name, class_name, WS_DISABLED,
                        CW_USEDEFAULT, CW_USEDEFAULT, CW_USEDEFAULT,
                        CW_USEDEFAULT, nullptr, nullptr, module, this);
  if (!hwnd)
    m_hWnd = nullptr;
  return hwnd;
}

LRESULT CALLBACK ServerImpl::WindowProc(HWND hwnd,
                                        UINT message,
                                        WPARAM wParam,
                                        LPARAM lParam) {
  auto self =
      reinterpret_cast<ServerImpl*>(::GetWindowLongPtrW(hwnd, GWLP_USERDATA));
  if (message == WM_NCCREATE) {
    auto create = reinterpret_cast<const CREATESTRUCTW*>(lParam);
    self = static_cast<ServerImpl*>(create->lpCreateParams);
    if (!self)
      return FALSE;
    ::SetLastError(ERROR_SUCCESS);
    if (!::SetWindowLongPtrW(hwnd, GWLP_USERDATA,
                             reinterpret_cast<LONG_PTR>(self)) &&
        ::GetLastError() != ERROR_SUCCESS)
      return FALSE;
    self->m_hWnd = hwnd;
  }
  if (!self)
    return ::DefWindowProcW(hwnd, message, wParam, lParam);
  if (message == WM_NCDESTROY) {
    ::SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
    self->m_hWnd = nullptr;
    return ::DefWindowProcW(hwnd, message, wParam, lParam);
  }
  return self->DispatchMessage(hwnd, message, wParam, lParam);
}

LRESULT ServerImpl::DispatchMessage(HWND hwnd,
                                    UINT message,
                                    WPARAM wParam,
                                    LPARAM lParam) {
  BOOL handled = TRUE;
  LRESULT result = 0;
  switch (message) {
    case WM_CREATE:
      try {
        result = OnCreate(message, wParam, lParam, handled);
      } catch (...) {
        return -1;
      }
      break;
    case WM_DESTROY:
      result = OnDestroy(message, wParam, lParam, handled);
      break;
    case WM_CLOSE:
      result = OnClose(message, wParam, lParam, handled);
      break;
    case WM_QUERYENDSESSION:
      result = OnQueryEndSystemSession(message, wParam, lParam, handled);
      break;
    case WM_ENDSESSION:
      result = OnEndSystemSession(message, wParam, lParam, handled);
      break;
    case WM_DWMCOLORIZATIONCOLORCHANGED:
    case WM_SETTINGCHANGE:
    case WM_SYSCOLORCHANGE:
    case WM_WEASEL_SERVICE_NOTIFY + 1:
    case WM_TIMER:
      result = OnColorChange(message, wParam, lParam, handled);
      break;
    case WM_COMMAND:
      result = OnCommand(message, wParam, lParam, handled);
      break;
    case WM_WEASEL_SERVICE_NOTIFY:
      result = OnServiceNotifyMessage(message, wParam, lParam, handled);
      break;
    default:
      handled = FALSE;
      break;
  }
  return handled ? result : ::DefWindowProcW(hwnd, message, wParam, lParam);
}

}  // namespace weasel
