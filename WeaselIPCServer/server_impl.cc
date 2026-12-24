module;
#include <windows.h>
#include <WeaselIPC.h>
#include <weasel_server_runtime.h>
#include <resource.h>

module weasel.ipc.server;
import std;
import weasel.log;
import weasel.system;
import weasel.system_theme;

using namespace weasel;

constexpr UINT_PTR color_refresh_timer = 1;
constexpr UINT_PTR tray_refresh_timer = 2;
constexpr UINT color_refresh_retry_ms = 30;
constexpr UINT tray_refresh_delay_ms = 100;

struct server_impl::theme_observer {
  theme_observer(HWND window, UINT message) : value(window, message) {}
  system_theme::observer value;
};

server_impl::server_impl()
    : server_impl([] {
        const auto name = current_server_pipe_name();
        return std::wstring(name.begin(), name.end());
      }()) {}

server_impl::server_impl(std::wstring pipe_name)
    : pipe_name_(std::move(pipe_name)),
      runtime_(create_server_runtime()),
      dark_mode_(weasel::is_user_dark_mode()) {}

server_impl::~server_impl() {
  finalize();
}

void server_impl::stop_listener() noexcept {
  if (const auto error = stop_server_runtime(*runtime_)) {
    try {
      weasel::log(weasel::log_level::error)
          << "IPC listener join failed: " << error;
    } catch (...) {
      // Cleanup must never unwind.
    }
  }
}

void server_impl::finalize() {
  stop_listener();
  if (window_ && ::IsWindow(window_))
    ::DestroyWindow(window_);
}

LRESULT server_impl::on_color_change(UINT message,
                                     WPARAM wparam,
                                     LPARAM lparam,
                                     BOOL& handled) {
  if (message == WM_TIMER && wparam == tray_refresh_timer) {
    ::KillTimer(window_, tray_refresh_timer);
    if (tray_refresh_callback_)
      tray_refresh_callback_();
    return 0;
  }
  if (message == WM_TIMER && wparam != color_refresh_timer) {
    handled = FALSE;
    return 0;
  }
  // A pipe worker may be waiting for a window operation on this thread.
  // The Rust gate must be tried, never waited on by the message loop.
  const int result = weasel_server_try_effect(
      &*runtime_,
      [](void* context) noexcept -> int {
        try {
          auto& self = *static_cast<server_impl*>(context);
          ::KillTimer(self.window_, color_refresh_timer);
          const bool palette_changed =
              self.system_colors_ && self.system_colors_->value.refresh();
          const BOOL dark_mode = weasel::is_user_dark_mode();
          if (self.request_handler_ &&
              (dark_mode != self.dark_mode_ || palette_changed)) {
            self.dark_mode_ = dark_mode;
            self.request_handler_->UpdateColorTheme(self.dark_mode_);
          }
          return 1;
        } catch (...) {
          return 0;
        }
      },
      this);
  if (!result)
    ::SetTimer(window_, color_refresh_timer, color_refresh_retry_ms, nullptr);
  else if (result < 0)
    weasel::log(weasel::log_level::error) << "Color theme update failed";
  return 0;
}

LRESULT server_impl::on_create(UINT message,
                               WPARAM wparam,
                               LPARAM lparam,
                               BOOL& handled) {
  // The title is set at creation, including for the isolated test window.
  system_colors_ =
      std::make_unique<theme_observer>(window_, WM_WEASEL_SERVICE_NOTIFY + 1);
  return 0;
}

LRESULT server_impl::on_close(UINT message,
                              WPARAM wparam,
                              LPARAM lparam,
                              BOOL& handled) {
  stop();
  return 0;
}

LRESULT server_impl::on_destroy(UINT message,
                                WPARAM wparam,
                                LPARAM lparam,
                                BOOL& handled) {
  ::KillTimer(window_, color_refresh_timer);
  ::KillTimer(window_, tray_refresh_timer);
  system_colors_.reset();
  handled = FALSE;
  return 1;
}

LRESULT server_impl::on_query_end_system_session(UINT message,
                                                 WPARAM wparam,
                                                 LPARAM lparam,
                                                 BOOL& handled) {
  return TRUE;
}

LRESULT server_impl::on_end_system_session(UINT message,
                                           WPARAM wparam,
                                           LPARAM lparam,
                                           BOOL& handled) {
  if (!wparam)
    return 0;
  stop_listener();
  if (request_handler_) {
    request_handler_->Finalize();
    request_handler_ = nullptr;
  }
  return 0;
}

LRESULT server_impl::on_command(UINT message,
                                WPARAM wparam,
                                LPARAM lparam,
                                BOOL& handled) {
  UINT id = LOWORD(wparam);
  // The Rust tray popup is an internal UI-thread message, not an IPC action.
  if (id == ID_WEASELTRAY_SHOW_MENU && message == WEASEL_IPC_TRAY_COMMAND) {
    handled = FALSE;
    return 0;
  }
  if (id == ID_WEASELTRAY_ENABLE_ASCII || id == ID_WEASELTRAY_DISABLE_ASCII) {
    // IPC commands already run under the Rust dispatch gate. A direct
    // WM_COMMAND on the window thread must not borrow engine state while
    // a pipe worker holds it, or block a worker making a sent window call.
    const bool ascii = id == ID_WEASELTRAY_ENABLE_ASCII;
    if (message == WEASEL_IPC_TRAY_COMMAND) {
      if (request_handler_)
        request_handler_->set_ascii_mode(static_cast<DWORD>(lparam), ascii);
    } else {
      struct option_effect {
        RequestHandler* handler;
        DWORD session;
        bool value;
      } effect{request_handler_, static_cast<DWORD>(lparam), ascii};
      const int result = weasel_server_try_effect(
          &*runtime_,
          [](void* context) noexcept -> int {
            try {
              const auto& option = *static_cast<const option_effect*>(context);
              if (option.handler)
                option.handler->set_ascii_mode(option.session, option.value);
              return 1;
            } catch (...) {
              return 0;
            }
          },
          &effect);
      if (result == 0)
        ::PostMessageW(window_, WM_COMMAND, wparam, lparam);
    }
    return 0;
  }

  const auto it = menu_handlers_.find(id);
  if (it == menu_handlers_.end()) {
    handled = FALSE;
    return 0;
  }
  it->second();  // execute command
  return 0;
}

LRESULT server_impl::on_service_notify(UINT message,
                                       WPARAM wparam,
                                       LPARAM lparam,
                                       BOOL& handled) {
  // Runs on the server message thread, NOT on a pipe worker thread and
  // without holding the dispatch gate, so that Shell_NotifyIcon inside the tray
  // update can never deadlock against the taskbar UI thread.
  if (wparam) {
    // The Explorer workaround delays applying the newest captured snapshot.
    ::SetTimer(window_, tray_refresh_timer, tray_refresh_delay_ms, nullptr);
  } else {
    ::KillTimer(window_, tray_refresh_timer);
    if (tray_refresh_callback_)
      tray_refresh_callback_();
  }
  return 0;
}

HWND server_impl::start() {
  auto instance = acquire_server_instance();
  const auto error = instance->error();
  if (error) {
    instance_guard_.reset();
    weasel::log(weasel::log_level::error)
        << "unable to acquire WeaselServer instance mutex: " << error;
    return nullptr;
  }

  instance_guard_.emplace(std::move(instance));
  HWND hwnd = create_message_window(WEASEL_IPC_WINDOW);
  if (!hwnd)
    weasel::log(weasel::log_level::error)
        << "server_impl::Create failed, error: " << GetLastError();

  return hwnd;
}

int server_impl::stop() noexcept {
  // DO NOT exit process or finalize here
  // Let WeaselServer handle this
  ::PostMessageW(window_, WM_QUIT, 0, 0);
  return 0;
}
