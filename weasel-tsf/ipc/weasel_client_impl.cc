module;
#include <windows.h>
#include <ipc/key_event.h>
#include <weasel_ipc_client_bridge.h>

module weasel.tsf.ipc_client;

import std;
import weasel.text;

namespace {
rust::Box<weasel::ipc_data::SessionClient> make_client(std::wstring_view pipe) {
  // Match the original client metadata: basename, Windows lowercasing,
  // and raw UTF-16 units (including unpaired surrogates).
  std::array<WCHAR, MAX_PATH> exe_path{};
  const auto written = GetModuleFileNameW(nullptr, exe_path.data(),
                                          static_cast<DWORD>(exe_path.size()));
  std::wstring app(exe_path.data(), std::min<size_t>(written, exe_path.size()));
  if (const auto separator = app.find_last_of(L"\\/");
      separator != std::wstring::npos)
    app.erase(0, separator + 1);
  weasel::to_lower(app);
  const std::vector<std::uint16_t> name_units(pipe.begin(), pipe.end());
  const std::vector<std::uint16_t> app_units(app.begin(), app.end());
  return weasel::ipc_data::new_session_client(
      {name_units.data(), name_units.size()},
      {app_units.data(), app_units.size()});
}
}  // namespace

using namespace weasel;
ipc_client_impl::ipc_client_impl() : ipc_client_impl(get_pipe_name()) {}
ipc_client_impl::ipc_client_impl(std::wstring pipe_name)
    : client_(make_client(pipe_name)) {}
bool ipc_client_impl::connect() {
  return client_->connect();
}
void ipc_client_impl::disconnect() {
  client_->disconnect();
}
void ipc_client_impl::shutdown_server() {
  client_->shutdown_server();
}
void ipc_client_impl::start_session() {
  client_->start_session();
}
void ipc_client_impl::end_session() {
  client_->end_session();
}
void ipc_client_impl::start_maintenance() {
  client_->start_maintenance();
}
void ipc_client_impl::end_maintenance() {
  client_->end_maintenance();
}
bool ipc_client_impl::echo() {
  return client_->echo();
}
bool ipc_client_impl::has_session() const noexcept {
  return client_->has_session();
}
void ipc_client_impl::abandon_input() noexcept {
  client_->abandon_input();
}
DWORD ipc_client_impl::last_transport_error() const noexcept {
  return client_->last_transport_error();
}
bool ipc_client_impl::process_key_event(key_event const& key) {
  return client_->process_key(key.packed());
}
bool ipc_client_impl::commit_composition() {
  return client_->commit_composition();
}
bool ipc_client_impl::clear_composition() {
  return client_->clear_composition();
}
bool ipc_client_impl::select_candidate_on_current_page(size_t index) {
  return client_->select_candidate(static_cast<DWORD>(index));
}
bool ipc_client_impl::highlight_candidate_on_current_page(size_t index) {
  return client_->highlight_candidate(static_cast<DWORD>(index));
}
bool ipc_client_impl::change_page(bool backward) {
  return client_->change_page(backward);
}
void ipc_client_impl::update_input_position(RECT const& rc) {
  client_->update_position(rc.left, rc.top, rc.bottom);
}
void ipc_client_impl::focus_in() {
  client_->focus_in();
}
void ipc_client_impl::focus_out() {
  client_->focus_out();
}
void ipc_client_impl::tray_command(UINT menu_id) {
  client_->tray_command(menu_id);
}
bool ipc_client_impl::get_response_data(response_handler const& handler) {
  if (!handler)
    return false;
  const auto body = client_->response();
  if (body.empty())
    return false;
  // The legacy callback accepts mutable wchar_t storage. Keep its access
  // confined to an owned copy instead of aliasing Rust's borrowed reply.
  const std::span units(body.data(), body.size());
  std::wstring text(units.begin(), units.end());
  return handler(text.data(), static_cast<DWORD>(text.size()));
}

ipc_client::ipc_client() : impl_(std::make_unique<ipc_client_impl>()) {}

ipc_client::~ipc_client() = default;

bool ipc_client::connect() {
  return impl_->connect();
}

void ipc_client::disconnect() {
  impl_->disconnect();
}

void ipc_client::shutdown_server() {
  impl_->shutdown_server();
}

bool ipc_client::process_key_event(key_event const& key_event) {
  return impl_->process_key_event(key_event);
}

bool ipc_client::commit_composition() {
  return impl_->commit_composition();
}

bool ipc_client::clear_composition() {
  return impl_->clear_composition();
}

bool ipc_client::select_candidate_on_current_page(size_t index) {
  return impl_->select_candidate_on_current_page(index);
}

bool ipc_client::highlight_candidate_on_current_page(size_t index) {
  return impl_->highlight_candidate_on_current_page(index);
}

bool ipc_client::change_page(bool backward) {
  return impl_->change_page(backward);
}

void ipc_client::update_input_position(RECT const& rc) {
  impl_->update_input_position(rc);
}

void ipc_client::focus_in() {
  impl_->focus_in();
}

void ipc_client::focus_out() {
  impl_->focus_out();
}

void ipc_client::start_session() {
  impl_->start_session();
}

void ipc_client::end_session() {
  impl_->end_session();
}

void ipc_client::start_maintenance() {
  impl_->start_maintenance();
}

void ipc_client::end_maintenance() {
  impl_->end_maintenance();
}

void ipc_client::tray_command(UINT menu_id) {
  impl_->tray_command(menu_id);
}

bool ipc_client::echo() {
  return impl_->echo();
}

bool ipc_client::has_session() const noexcept {
  return impl_->has_session();
}

void ipc_client::abandon_input() noexcept {
  impl_->abandon_input();
}

DWORD ipc_client::last_transport_error() const noexcept {
  return impl_->last_transport_error();
}

bool ipc_client::get_response_data(response_handler handler) {
  return impl_->get_response_data(handler);
}
