#include <WeaselIPC.h>

import std;
import weasel.ipc.server;

namespace weasel {
struct Server::implementation {
  server_impl value;
};

Server::Server() : impl_(std::make_unique<implementation>()) {}
Server::~Server() = default;
HWND Server::Start() {
  return impl_->value.start();
}
int Server::Stop() {
  return impl_->value.stop();
}
int Server::Run(const std::function<int()>& message_loop) {
  return impl_->value.run(message_loop);
}
weasel_engine_view Server::prepare_engine(const WeaselRuntimeTraits& traits) {
  return impl_->value.prepare_engine(traits);
}
void Server::SetRequestHandler(RequestHandler* handler) {
  impl_->value.set_request_handler(handler);
}
void Server::AddMenuHandler(UINT id, CommandHandler handler) {
  impl_->value.add_menu_handler(id, std::move(handler));
}
void Server::ClearMenuHandlers() {
  impl_->value.clear_menu_handlers();
}
void Server::SetTrayRefreshCallback(std::function<void()> callback) {
  impl_->value.set_tray_refresh_callback(std::move(callback));
}
HWND Server::GetHWnd() {
  return impl_->value.window();
}
}  // namespace weasel
