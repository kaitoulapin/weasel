#include <preview.h>
#include <weasel_preview_bridge.h>
#include <wil/resource.h>

import std;

namespace {

// Capture the virtual desktop once, solely in memory, so the picker neither
// samples its own overlay nor delivers clicks to the applications beneath it.
class desktop_picker {
 public:
  desktop_picker() = default;
  desktop_picker(const desktop_picker&) = delete;
  desktop_picker& operator=(const desktop_picker&) = delete;
  desktop_picker(desktop_picker&&) = delete;
  desktop_picker& operator=(desktop_picker&&) = delete;
  ~desktop_picker() { close(); }

  int run(std::uint32_t& result) {
    dpi_.reset(SetThreadDpiAwarenessContext(
        DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2));
    if (!dpi_)
      return -1;
    x_ = GetSystemMetrics(SM_XVIRTUALSCREEN);
    y_ = GetSystemMetrics(SM_YVIRTUALSCREEN);
    width_ = GetSystemMetrics(SM_CXVIRTUALSCREEN);
    height_ = GetSystemMetrics(SM_CYVIRTUALSCREEN);
    if (width_ <= 0 || height_ <= 0)
      return -1;
    {
      const auto desktop = wil::GetDC(nullptr);
      if (!desktop)
        return -1;
      memory_.reset(CreateCompatibleDC(desktop.get()));
      bitmap_.reset(CreateCompatibleBitmap(desktop.get(), width_, height_));
      if (!memory_ || !bitmap_)
        return -1;
      const auto previous = SelectObject(memory_.get(), bitmap_.get());
      if (!previous || previous == HGDI_ERROR)
        return -1;
      previous_ = wil::unique_select_object(
          wil::select_result(previous, memory_.get()));
      if (!BitBlt(memory_.get(), 0, 0, width_, height_, desktop.get(), x_, y_,
                  SRCCOPY | CAPTUREBLT))
        return -1;
    }

    const auto instance = GetModuleHandleW(nullptr);
    constexpr std::wstring_view window_class = L"WeaselDesktopColorPicker";
    WNDCLASSW wc{};
    wc.lpfnWndProc = window_proc;
    wc.hInstance = instance;
    wc.hCursor = LoadCursorW(nullptr, IDC_CROSS);
    wc.lpszClassName = window_class.data();
    if (!RegisterClassW(&wc) && GetLastError() != ERROR_CLASS_ALREADY_EXISTS)
      return -1;
    window_ = CreateWindowExW(
        WS_EX_TOPMOST | WS_EX_TOOLWINDOW, window_class.data(), L"", WS_POPUP,
        x_, y_, width_, height_, nullptr, nullptr, instance, this);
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
    constexpr std::uint32_t opaque_alpha = 0xff000000u;
    result = opaque_alpha | static_cast<std::uint32_t>(color_);
    return 1;
  }

 private:
  void close() noexcept {
    if (window_ && IsWindow(window_) && !closing_) {
      closing_ = true;
      DestroyWindow(window_);
    }
  }

  static LRESULT CALLBACK window_proc(HWND window,
                                      UINT message,
                                      WPARAM wp,
                                      LPARAM lp) noexcept {
    // Windows transports the creating object pointer via LPARAM and user data.
    // NOLINTBEGIN(cppcoreguidelines-pro-type-reinterpret-cast)
    if (message == WM_NCCREATE) {
      const auto* create = reinterpret_cast<CREATESTRUCTW*>(lp);
      SetWindowLongPtrW(window, GWLP_USERDATA,
                        reinterpret_cast<LONG_PTR>(create->lpCreateParams));
    }
    auto* self = reinterpret_cast<desktop_picker*>(
        GetWindowLongPtrW(window, GWLP_USERDATA));
    // NOLINTEND(cppcoreguidelines-pro-type-reinterpret-cast)
    if (!self)
      return DefWindowProcW(window, message, wp, lp);
    switch (message) {
      case WM_ERASEBKGND:
        return 1;
      case WM_PAINT: {
        PAINTSTRUCT paint{};
        const auto target = wil::BeginPaint(window, &paint);
        const auto& r = paint.rcPaint;
        if (target)
          BitBlt(target.get(), r.left, r.top, r.right - r.left,
                 r.bottom - r.top, self->memory_.get(), r.left, r.top, SRCCOPY);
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
            self->color_ = GetPixel(self->memory_.get(), x, y);
            self->picked_ = self->color_ != CLR_INVALID;
          }
        }
        // Keep the overlay until button-up, avoiding a click-through.
        return 0;
      }
      case WM_LBUTTONUP:
      case WM_RBUTTONUP:
      case WM_CLOSE:
        self->close();
        return 0;
      case WM_KEYDOWN:
        if (wp == VK_ESCAPE) {
          self->picked_ = false;
          self->close();
          return 0;
        }
        break;
      case WM_ACTIVATE:
        if (LOWORD(wp) == WA_INACTIVE && !self->closing_) {
          self->picked_ = false;
          self->close();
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

  using dpi_context = wil::unique_any<DPI_AWARENESS_CONTEXT,
                                      decltype(&::SetThreadDpiAwarenessContext),
                                      ::SetThreadDpiAwarenessContext>;
  dpi_context dpi_;
  // WM_NCDESTROY clears the window handle synchronously; close owns
  // destruction.
  HWND window_ = nullptr;
  // Reverse member destruction restores the selected object before deleting it.
  wil::unique_hdc memory_;
  wil::unique_hbitmap bitmap_;
  wil::unique_select_object previous_;
  int x_ = 0;
  int y_ = 0;
  int width_ = 0;
  int height_ = 0;
  COLORREF color_ = CLR_INVALID;
  bool picked_ = false;
  bool closing_ = false;
};

}  // namespace

weasel::native_preview::pick_result
weasel::native_preview::pick_color() noexcept {
  try {
    desktop_picker picker;
    std::uint32_t color{};
    const auto status = picker.run(color);
    return {status, color};
  } catch (...) {
    return {-1, 0};
  }
}
