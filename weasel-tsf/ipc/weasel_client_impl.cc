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
ClientImpl::ClientImpl() : ClientImpl(GetPipeName()) {}
ClientImpl::ClientImpl(std::wstring pipe_name)
    : client_(make_client(pipe_name)) {}
bool ClientImpl::Connect() {
  return client_->connect();
}
void ClientImpl::Disconnect() {
  client_->disconnect();
}
void ClientImpl::ShutdownServer() {
  client_->shutdown_server();
}
void ClientImpl::StartSession() {
  client_->start_session();
}
void ClientImpl::EndSession() {
  client_->end_session();
}
void ClientImpl::StartMaintenance() {
  client_->start_maintenance();
}
void ClientImpl::EndMaintenance() {
  client_->end_maintenance();
}
bool ClientImpl::Echo() {
  return client_->echo();
}
bool ClientImpl::has_session() const noexcept {
  return client_->has_session();
}
void ClientImpl::AbandonInput() noexcept {
  client_->abandon_input();
}
DWORD ClientImpl::last_transport_error() const noexcept {
  return client_->last_transport_error();
}
bool ClientImpl::ProcessKeyEvent(key_event const& key) {
  return client_->process_key(key.packed());
}
bool ClientImpl::CommitComposition() {
  return client_->commit_composition();
}
bool ClientImpl::ClearComposition() {
  return client_->clear_composition();
}
bool ClientImpl::SelectCandidateOnCurrentPage(size_t index) {
  return client_->select_candidate(static_cast<DWORD>(index));
}
bool ClientImpl::HighlightCandidateOnCurrentPage(size_t index) {
  return client_->highlight_candidate(static_cast<DWORD>(index));
}
bool ClientImpl::ChangePage(bool backward) {
  return client_->change_page(backward);
}
void ClientImpl::UpdateInputPosition(RECT const& rc) {
  client_->update_position(rc.left, rc.top, rc.bottom);
}
void ClientImpl::FocusIn() {
  client_->focus_in();
}
void ClientImpl::FocusOut() {
  client_->focus_out();
}
void ClientImpl::TrayCommand(UINT menu_id) {
  client_->tray_command(menu_id);
}
bool ClientImpl::GetResponseData(ResponseHandler const& handler) {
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

Client::Client() : m_pImpl(std::make_unique<ClientImpl>()) {}

Client::~Client() = default;

bool Client::Connect() {
  return m_pImpl->Connect();
}

void Client::Disconnect() {
  m_pImpl->Disconnect();
}

void Client::ShutdownServer() {
  m_pImpl->ShutdownServer();
}

bool Client::ProcessKeyEvent(key_event const& key_event) {
  return m_pImpl->ProcessKeyEvent(key_event);
}

bool Client::CommitComposition() {
  return m_pImpl->CommitComposition();
}

bool Client::ClearComposition() {
  return m_pImpl->ClearComposition();
}

bool Client::SelectCandidateOnCurrentPage(size_t index) {
  return m_pImpl->SelectCandidateOnCurrentPage(index);
}

bool Client::HighlightCandidateOnCurrentPage(size_t index) {
  return m_pImpl->HighlightCandidateOnCurrentPage(index);
}

bool Client::ChangePage(bool backward) {
  return m_pImpl->ChangePage(backward);
}

void Client::UpdateInputPosition(RECT const& rc) {
  m_pImpl->UpdateInputPosition(rc);
}

void Client::FocusIn() {
  m_pImpl->FocusIn();
}

void Client::FocusOut() {
  m_pImpl->FocusOut();
}

void Client::StartSession() {
  m_pImpl->StartSession();
}

void Client::EndSession() {
  m_pImpl->EndSession();
}

void Client::StartMaintenance() {
  m_pImpl->StartMaintenance();
}

void Client::EndMaintenance() {
  m_pImpl->EndMaintenance();
}

void Client::TrayCommand(UINT menu_id) {
  m_pImpl->TrayCommand(menu_id);
}

bool Client::Echo() {
  return m_pImpl->Echo();
}

bool Client::has_session() const noexcept {
  return m_pImpl->has_session();
}

void Client::AbandonInput() noexcept {
  m_pImpl->AbandonInput();
}

DWORD Client::last_transport_error() const noexcept {
  return m_pImpl->last_transport_error();
}

bool Client::GetResponseData(ResponseHandler handler) {
  return m_pImpl->GetResponseData(handler);
}
