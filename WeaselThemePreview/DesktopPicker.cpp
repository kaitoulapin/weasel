#include <windows.h>
#include <cstdint>

namespace {

// Capture the virtual desktop once, solely in memory, so the picker neither
// samples its own overlay nor delivers clicks to the applications beneath it.
class DesktopPicker {
 public:
  ~DesktopPicker() {
    Close();
    if (memory_ && previous_ && previous_ != HGDI_ERROR)
      SelectObject(memory_, previous_);
    if (bitmap_)
      DeleteObject(bitmap_);
    if (memory_)
      DeleteDC(memory_);
    if (dpi_)
      SetThreadDpiAwarenessContext(dpi_);
  }

  int Run(uint32_t* result) {
    dpi_ = SetThreadDpiAwarenessContext(
        DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    if (!dpi_)
      return -1;
    x_ = GetSystemMetrics(SM_XVIRTUALSCREEN);
    y_ = GetSystemMetrics(SM_YVIRTUALSCREEN);
    width_ = GetSystemMetrics(SM_CXVIRTUALSCREEN);
    height_ = GetSystemMetrics(SM_CYVIRTUALSCREEN);
    if (width_ <= 0 || height_ <= 0)
      return -1;
    HDC desktop = GetDC(nullptr);
    if (!desktop)
      return -1;
    memory_ = CreateCompatibleDC(desktop);
    bitmap_ = CreateCompatibleBitmap(desktop, width_, height_);
    if (memory_ && bitmap_)
      previous_ = SelectObject(memory_, bitmap_);
    const bool captured = previous_ && previous_ != HGDI_ERROR &&
                          BitBlt(memory_, 0, 0, width_, height_, desktop, x_,
                                 y_, SRCCOPY | CAPTUREBLT);
    ReleaseDC(nullptr, desktop);
    if (!captured)
      return -1;

    const auto instance = GetModuleHandleW(nullptr);
    constexpr wchar_t kClass[] = L"WeaselDesktopColorPicker";
    WNDCLASSW wc{};
    wc.lpfnWndProc = WindowProc;
    wc.hInstance = instance;
    wc.hCursor = LoadCursorW(nullptr, IDC_CROSS);
    wc.lpszClassName = kClass;
    if (!RegisterClassW(&wc) && GetLastError() != ERROR_CLASS_ALREADY_EXISTS)
      return -1;
    window_ = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW, kClass, L"",
                              WS_POPUP, x_, y_, width_, height_, nullptr,
                              nullptr, instance, this);
    if (!window_)
      return -1;
    ShowWindow(window_, SW_SHOW);
    SetForegroundWindow(window_);
    if (GetForegroundWindow() != window_)
      return -1;
    SetFocus(window_);
    UpdateWindow(window_);
    MSG message{};
    while (window_ && IsWindow(window_)) {
      const auto status = GetMessageW(&message, nullptr, 0, 0);
      if (status <= 0)
        return status == -1 ? -1 : 0;
      TranslateMessage(&message);
      DispatchMessageW(&message);
    }
    if (!picked_)
      return 0;
    *result = 0xff000000u | static_cast<uint32_t>(color_);
    return 1;
  }

 private:
  void Close() {
    if (window_ && IsWindow(window_) && !closing_) {
      closing_ = true;
      DestroyWindow(window_);
    }
  }

  static LRESULT CALLBACK WindowProc(HWND window,
                                     UINT message,
                                     WPARAM wp,
                                     LPARAM lp) {
    if (message == WM_NCCREATE) {
      const auto* create = reinterpret_cast<CREATESTRUCTW*>(lp);
      SetWindowLongPtrW(window, GWLP_USERDATA,
                        reinterpret_cast<LONG_PTR>(create->lpCreateParams));
    }
    auto* self = reinterpret_cast<DesktopPicker*>(
        GetWindowLongPtrW(window, GWLP_USERDATA));
    if (!self)
      return DefWindowProcW(window, message, wp, lp);
    switch (message) {
      case WM_ERASEBKGND:
        return 1;
      case WM_PAINT: {
        PAINTSTRUCT paint{};
        HDC target = BeginPaint(window, &paint);
        const auto& r = paint.rcPaint;
        BitBlt(target, r.left, r.top, r.right - r.left, r.bottom - r.top,
               self->memory_, r.left, r.top, SRCCOPY);
        EndPaint(window, &paint);
        return 0;
      }
      case WM_LBUTTONDOWN: {
        // Convert the real screen cursor to the capture coordinates, including
        // monitors to the left or above the system's primary display.
        POINT cursor{};
        if (GetCursorPos(&cursor)) {
          const auto x = cursor.x - self->x_;
          const auto y = cursor.y - self->y_;
          if (x >= 0 && y >= 0 && x < self->width_ && y < self->height_) {
            self->color_ = GetPixel(self->memory_, x, y);
            self->picked_ = self->color_ != CLR_INVALID;
          }
        }
        // Keep the overlay until button-up, avoiding a click-through.
        return 0;
      }
      case WM_LBUTTONUP:
      case WM_RBUTTONUP:
      case WM_CLOSE:
        self->Close();
        return 0;
      case WM_KEYDOWN:
        if (wp == VK_ESCAPE) {
          self->picked_ = false;
          self->Close();
          return 0;
        }
        break;
      case WM_ACTIVATE:
        if (LOWORD(wp) == WA_INACTIVE && !self->closing_) {
          self->picked_ = false;
          self->Close();
          return 0;
        }
        break;
      case WM_NCDESTROY:
        self->window_ = nullptr;
        SetWindowLongPtrW(window, GWLP_USERDATA, 0);
        break;
    }
    return DefWindowProcW(window, message, wp, lp);
  }

  DPI_AWARENESS_CONTEXT dpi_ = nullptr;
  HWND window_ = nullptr;
  HDC memory_ = nullptr;
  HBITMAP bitmap_ = nullptr;
  HGDIOBJ previous_ = nullptr;
  int x_ = 0, y_ = 0, width_ = 0, height_ = 0;
  COLORREF color_ = CLR_INVALID;
  bool picked_ = false;
  bool closing_ = false;
};

}  // namespace

extern "C" __declspec(dllexport) int weasel_preview_pick_color(
    uint32_t* result) noexcept {
  if (!result)
    return -1;
  try {
    DesktopPicker picker;
    return picker.Run(result);
  } catch (...) {
    return -1;
  }
}
