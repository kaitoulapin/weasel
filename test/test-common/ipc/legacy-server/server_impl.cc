module;
#include <windows.h>
#include "../legacy_protocol.h"
#include "server.h"
#include <weasel_server_runtime.h>
#include <resource.h>

module weasel.ipc.server;
import std;
import weasel.log;
import weasel.system;
import weasel.system_theme;

using namespace weasel;

struct server_impl::theme_observer {
  explicit theme_observer(const weasel_system_palette& palette)
      : value(std::to_array(palette.colors)) {}
  system_theme::observed_palette value;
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
  window_owner_.reset();
}

bool server_impl::refresh_color_theme(const weasel_system_palette& palette) {
  const bool palette_changed =
      system_colors_ &&
      system_colors_->value.refresh(std::to_array(palette.colors));
  const BOOL dark_mode = weasel::is_user_dark_mode();
  if (request_handler_ && (dark_mode != dark_mode_ || palette_changed)) {
    dark_mode_ = dark_mode;
    request_handler_->UpdateColorTheme(dark_mode_);
  }
  return true;
}

void server_impl::end_system_session() {
  stop_listener();
  if (request_handler_) {
    request_handler_->Finalize();
    request_handler_ = nullptr;
  }
}

void server_impl::refresh_tray() {
  if (tray_refresh_callback_)
    tray_refresh_callback_();
}

HWND server_impl::create_message_window(const wchar_t* class_name) {
  if (window())
    return window();
  window_owner_.reset();
  // Native callbacks only touch the remaining C++ engine/UI effects. The
  // Rust owner routes messages and serializes the applicable effects.
  constexpr weasel_server_window_callbacks callbacks{
      .created = [](void* context, std::intptr_t hwnd,
                    const weasel_system_palette* palette) noexcept -> int {
        try {
          auto& self = *static_cast<server_impl*>(context);
          // NOLINTNEXTLINE(cppcoreguidelines-pro-type-reinterpret-cast)
          self.window_.store(reinterpret_cast<HWND>(hwnd));
          self.system_colors_ = std::make_unique<theme_observer>(*palette);
          return 1;
        } catch (...) {
          return 0;
        }
      },
      .destroyed =
          [](void* context) noexcept {
            static_cast<server_impl*>(context)->system_colors_.reset();
          },
      .closed =
          [](void* context) noexcept {
            static_cast<server_impl*>(context)->window_.store(nullptr);
          },
      .end_session =
          [](void* context) noexcept {
            try {
              static_cast<server_impl*>(context)->end_system_session();
            } catch (...) {
            }
          },
      .refresh_theme =
          [](void* context,
             const weasel_system_palette* palette) noexcept -> int {
        try {
          return static_cast<server_impl*>(context)->refresh_color_theme(
              *palette);
        } catch (...) {
          try {
            weasel::log(weasel::log_level::error)
                << "Color theme update failed";
          } catch (...) {
          }
          return 0;
        }
      },
      .command = [](void* context, std::size_t wparam,
                    std::intptr_t lparam) noexcept -> int {
        try {
          BOOL handled = TRUE;
          static_cast<server_impl*>(context)->on_command(WM_COMMAND, wparam,
                                                         lparam, handled);
          return handled;
        } catch (...) {
          return TRUE;
        }
      },
      .refresh_tray =
          [](void* context) noexcept {
            try {
              static_cast<server_impl*>(context)->refresh_tray();
            } catch (...) {
            }
          },
  };
  constexpr weasel_server_window_options options{WM_WEASEL_SERVICE_NOTIFY,
                                                 ID_WEASELTRAY_ENABLE_ASCII,
                                                 ID_WEASELTRAY_DISABLE_ASCII};
  std::uint32_t error{};
  window_owner_.reset(weasel_server_window_create(
      &*runtime_, this, class_name, std::wstring_view(class_name).size(),
      &callbacks, options, &error));
  if (!window_owner_)
    ::SetLastError(error);
  return window();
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
    // IPC and direct WM_COMMAND ASCII actions are gated by Rust.
    const bool ascii = id == ID_WEASELTRAY_ENABLE_ASCII;
    if (request_handler_)
      request_handler_->set_ascii_mode(static_cast<DWORD>(lparam), ascii);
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
  if (const auto hwnd = window())
    ::PostMessageW(hwnd, WM_QUIT, 0, 0);
  return 0;
}
