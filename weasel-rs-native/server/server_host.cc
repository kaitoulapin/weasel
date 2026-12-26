#include <windows.h>
#include <WeaselIPC.h>
#include <WeaselUI.h>
#include <wil/resource.h>
#include <weasel_desktop_bridge.h>
#include "server_host.h"

import std;
import weasel.engine.native;
import weasel.log;

namespace weasel::desktop {
namespace {
template <typename Operation>
  requires std::invocable<Operation>
decltype(auto) native_call(Operation&& operation) {
  try {
    return std::invoke(std::forward<Operation>(operation));
  } catch (DWORD error) {
    throw std::system_error(static_cast<int>(error), std::system_category(),
                            "native server operation");
  } catch (const std::exception&) {
    throw;
  } catch (...) {
    throw std::runtime_error("unknown native server exception");
  }
}

rust::Slice<const std::uint16_t> wide_units(std::wstring_view value) noexcept {
  static_assert(sizeof(wchar_t) == sizeof(std::uint16_t));
  // Win32 and Rust use the same UTF-16 code units.
  // NOLINTNEXTLINE(cppcoreguidelines-pro-type-reinterpret-cast)
  return {reinterpret_cast<const std::uint16_t*>(value.data()), value.size()};
}
}  // namespace

struct native_host::implementation {
  weasel::Server server;
  weasel::UI ui;
  std::unique_ptr<native_engine_handler> handler =
      std::make_unique<native_engine_handler>(server, &ui);
  bool ui_created = false;
  bool initialized = false;

  implementation() { server.SetRequestHandler(handler.get()); }

  void refresh(const tray_mailbox& mailbox, bool delayed) {
    const auto& style = ui.style();
    const auto& status = ui.status();
    mailbox.submit(style.display_tray_icon, handler->is_disabled(),
                   status.ascii_mode, wide_units(style.current_zhung_icon),
                   wide_units(style.current_ascii_icon), delayed);
  }
};

native_host::native_host() : impl_(std::make_unique<implementation>()) {}
native_host::~native_host() {
  try {
    shutdown();
  } catch (...) {
    // Never unwind during teardown.
  }
}

std::unique_ptr<native_host> create_native_host() {
  return native_call([] {
    weasel::load_log_level();
    return std::make_unique<native_host>();
  });
}

rust::isize native_host::start_window() {
  return native_call([&] {
    // NOLINTNEXTLINE(cppcoreguidelines-pro-type-reinterpret-cast)
    const auto window = reinterpret_cast<std::intptr_t>(impl_->server.Start());
    return static_cast<rust::isize>(window);
  });
}

void native_host::initialize_renderer() {
  native_call([&] {
    if (!impl_->ui.Create(impl_->server.GetHWnd()))
      throw std::runtime_error("could not create candidate UI");
    impl_->ui_created = true;
    impl_->initialized = true;
    impl_->handler->Initialize();
  });
}

std::uint8_t native_host::independent_render_mode() const noexcept {
  return impl_->ui.style().independent_render_mode;
}

std::uint8_t native_host::renderer_priority() const noexcept {
  return impl_->handler->renderer_priority();
}

bool native_host::tray_visible() const noexcept {
  return impl_->ui.style().display_tray_icon;
}

std::int32_t native_host::run(const desktop_state& desktop) {
  const auto& mailbox = desktop.mailbox();
  const auto& commands = desktop.commands();
  auto& server = impl_->server;
  // The Rust desktop owns these objects; all callback borrows are scoped to
  // this call. Server::Run joins the listener before returning.
  auto cleanup = wil::scope_exit([&] {
    impl_->handler->set_update_callback({});
    impl_->handler->set_renderer_preferences_callback({});
    server.SetTrayRefreshCallback({});
    server.ClearMenuHandlers();
    mailbox.disable();
  });
  // NOLINTNEXTLINE(cppcoreguidelines-pro-type-reinterpret-cast)
  mailbox.bind(reinterpret_cast<std::intptr_t>(server.GetHWnd()),
               WM_WEASEL_SERVICE_NOTIFY);
  impl_->handler->set_update_callback(
      [&](bool delayed) { impl_->refresh(mailbox, delayed); });
  impl_->handler->set_renderer_preferences_callback(
      [&desktop](std::uint8_t mode, std::uint8_t priority) {
        desktop.renderer_preferences(mode, priority);
      });
  server.SetTrayRefreshCallback([&] { mailbox.mark_ready(); });
  for (auto id : commands.ids())
    server.AddMenuHandler(id, [&commands, id] { return commands.enqueue(id); });
  impl_->refresh(mailbox, false);
  return native_call(
      [&] { return server.Run([&] { return desktop.message_loop(); }); });
}

void native_host::shutdown() {
  native_call([&] {
    auto release_ui = wil::scope_exit([&] {
      if (std::exchange(impl_->ui_created, false))
        impl_->ui.Destroy();
      impl_->server.SetRequestHandler(nullptr);
    });
    if (std::exchange(impl_->initialized, false))
      impl_->handler->Finalize();
  });
}
}  // namespace weasel::desktop
