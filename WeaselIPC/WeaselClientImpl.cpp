#include <windows.h>
#include "WeaselClientImpl.h"

import std;
import weasel.text;

using namespace weasel;

ClientImpl::ClientImpl() : ClientImpl(GetPipeName()) {}

ClientImpl::ClientImpl(std::wstring pipe_name)
    : session_id(0), channel(std::move(pipe_name)) {
  _InitializeClientInfo();
}

ClientImpl::~ClientImpl() {
  if (channel.Connected())
    Disconnect();
}

void ClientImpl::_InitializeClientInfo() {
  // get app name
  WCHAR exe_path[MAX_PATH] = {0};
  GetModuleFileName(NULL, exe_path, MAX_PATH);
  std::wstring path = exe_path;
  size_t separator_pos = path.find_last_of(L"\\/");
  if (separator_pos < path.size())
    app_name = path.substr(separator_pos + 1);
  else
    app_name = path;
  to_lower(app_name);
}

bool ClientImpl::Connect() {
  if (::GetTickCount64() < retry_after_)
    return false;
  if (!channel.Connect()) {
    last_error_ = ERROR_PIPE_NOT_CONNECTED;
    _Backoff();
    return false;
  }
  return true;
}

void ClientImpl::Disconnect() {
  if (_Active())
    EndSession();
  session_id = 0;
  retired_session_id_ = 0;
  needs_reset_ = false;
  channel.Disconnect();
  _Recovered();
}

void ClientImpl::ShutdownServer() {
  _SendMessage(WEASEL_IPC_SHUTDOWN_SERVER, 0, 0);
}

bool ClientImpl::ProcessKeyEvent(KeyEvent const& keyEvent) {
  if (!_Active())
    return false;

  LRESULT ret =
      _SendMessage(WEASEL_IPC_PROCESS_KEY_EVENT, keyEvent, session_id);
  // A real key dispatch includes its state snapshot even when not eaten.
  // Header-only zero indicates the session became unavailable after Echo.
  if (ret == 0 && session_id != 0 && !channel.has_response_data()) {
    _RetireSession();
    channel.Disconnect();
    _Backoff();
  }
  return ret != 0;
}

bool ClientImpl::CommitComposition() {
  if (!_Active())
    return false;

  LRESULT ret = _SendMessage(WEASEL_IPC_COMMIT_COMPOSITION, 0, session_id);
  return ret != 0;
}

bool ClientImpl::ClearComposition() {
  if (!_Active())
    return false;

  LRESULT ret = _SendMessage(WEASEL_IPC_CLEAR_COMPOSITION, 0, session_id);
  return ret != 0;
}

bool ClientImpl::SelectCandidateOnCurrentPage(size_t index) {
  if (!_Active())
    return false;
  LRESULT ret = _SendMessage(WEASEL_IPC_SELECT_CANDIDATE_ON_CURRENT_PAGE, index,
                             session_id);
  return ret != 0;
}

bool ClientImpl::HighlightCandidateOnCurrentPage(size_t index) {
  if (!_Active())
    return false;
  LRESULT ret = _SendMessage(WEASEL_IPC_HIGHLIGHT_CANDIDATE_ON_CURRENT_PAGE,
                             index, session_id);
  return ret != 0;
}

bool ClientImpl::ChangePage(bool backward) {
  if (!_Active())
    return false;
  LRESULT ret = _SendMessage(WEASEL_IPC_CHANGE_PAGE, backward, session_id);
  return ret != 0;
}

void ClientImpl::UpdateInputPosition(RECT const& rc) {
  if (!_Active())
    return;
  /*
  移位标志 = 1bit == 0
  height:0~127 = 7bit
  top:-2048~2047 = 12bit（有符号）
  left:-2048~2047 = 12bit（有符号）

  高解析度下：
  移位标志 = 1bit == 1
  height:0~254 = 7bit（舍弃低1位）
  top:-4096~4094 = 12bit（有符号，舍弃低1位）
  left:-4096~4094 = 12bit（有符号，舍弃低1位）
  */
  int hi_res =
      static_cast<int>(rc.bottom - rc.top >= 128 || rc.left < -2048 ||
                       rc.left >= 2048 || rc.top < -2048 || rc.top >= 2048);
  int left = max(-2048, min(2047, rc.left >> hi_res));
  int top = max(-2048, min(2047, rc.top >> hi_res));
  int height = max(0, min(127, (rc.bottom - rc.top) >> hi_res));
  DWORD compressed_rect = ((hi_res & 0x01) << 31) | ((height & 0x7f) << 24) |
                          ((top & 0xfff) << 12) | (left & 0xfff);
  _SendMessage(WEASEL_IPC_UPDATE_INPUT_POS, compressed_rect, session_id);
}

void ClientImpl::FocusIn() {
  if (!_Active())
    return;
  DWORD client_caps = 0; /* TODO */
  _SendMessage(WEASEL_IPC_FOCUS_IN, client_caps, session_id);
}

void ClientImpl::FocusOut() {
  if (!_Active())
    return;
  _SendMessage(WEASEL_IPC_FOCUS_OUT, 0, session_id);
}

void ClientImpl::TrayCommand(UINT menuId) {
  _SendMessage(WEASEL_IPC_TRAY_COMMAND, menuId, session_id);
}

void ClientImpl::StartSession() {
  if (::GetTickCount64() < retry_after_ || !channel.Connected())
    return;
  // A read-only timeout says nothing about session liveness. Probe the
  // previous identity before allocating another expensive engine.
  if (session_id) {
    if (Echo() || session_id || ::GetTickCount64() < retry_after_)
      return;
  }
  // Never replay an input whose acknowledgement was lost. Retire the old
  // engine before creating its successor; failed retirement is retryable.
  if (retired_session_id_) {
    if (!_TrySendMessage(WEASEL_IPC_END_SESSION, 0, retired_session_id_))
      return;
    retired_session_id_ = 0;
  }
  _WriteClientInfo();
  const auto ret = _TrySendMessage(WEASEL_IPC_START_SESSION, 0, 0);
  session_id = ret ? static_cast<UINT>(*ret) : 0;
  if (session_id) {
    needs_reset_ = false;
    _Recovered();
  } else if (ret) {
    _Backoff();
  }
}

void ClientImpl::EndSession() {
  _SendMessage(WEASEL_IPC_END_SESSION, 0, session_id);
  session_id = 0;
  needs_reset_ = false;
}

void ClientImpl::StartMaintenance() {
  _SendMessage(WEASEL_IPC_START_MAINTENANCE, 0, 0);
  session_id = 0;
}

void ClientImpl::EndMaintenance() {
  _SendMessage(WEASEL_IPC_END_MAINTENANCE, 0, 0);
  session_id = 0;
}

bool ClientImpl::Echo() {
  if (!_Active())
    return false;

  const auto expected = session_id;
  const auto serverEcho = _TrySendMessage(WEASEL_IPC_ECHO, 0, expected);
  if (!serverEcho)
    return false;  // transport failure is not a negative session reply
  if (static_cast<UINT>(*serverEcho) != expected) {
    session_id = 0;
    needs_reset_ = false;
    return false;
  }
  // TSF may already have passed a key to the host while disconnected. Do
  // not resurrect a stale composition when resuming the same loaded engine.
  if (needs_reset_) {
    if (!_TrySendMessage(WEASEL_IPC_CLEAR_COMPOSITION, 0, expected))
      return false;
    needs_reset_ = false;
  }
  _Recovered();
  return true;
}

bool ClientImpl::GetResponseData(ResponseHandler const& handler) {
  if (!handler) {
    return false;
  }

  return channel.HandleResponseData(handler);
}

bool ClientImpl::_WriteClientInfo() {
  channel << L"action=session\n";
  channel << L"session.client_app=" << app_name.c_str() << L"\n";
  channel << L"session.client_type=tsf\n";
  channel << L".\n";
  return true;
}

void ClientImpl::_Backoff() noexcept {
  retry_after_ = ::GetTickCount64() + retry_delay_ms_;
  retry_delay_ms_ = min(retry_delay_ms_ * 2, 1000u);
}

void ClientImpl::_Recovered() noexcept {
  retry_after_ = 0;
  retry_delay_ms_ = 250;
}

void ClientImpl::_RetireSession() noexcept {
  if (session_id)
    retired_session_id_ = session_id;
  session_id = 0;
  needs_reset_ = false;
}

void ClientImpl::AbandonInput() noexcept {
  if (session_id)
    needs_reset_ = true;
}

std::optional<LRESULT> ClientImpl::_TrySendMessage(WEASEL_IPC_COMMAND Msg,
                                                   DWORD wParam,
                                                   DWORD lParam) {
  if (::GetTickCount64() < retry_after_)
    return std::nullopt;
  try {
    PipeMessage req{Msg, wParam, lParam};
    // Session creation may load dictionaries and Lua components. Keep the
    // ordinary 500 ms input deadline, but allow a bounded cold startup.
    constexpr DWORD session_start_timeout_ms = 3000;
    const auto result = channel.Transact(
        req, Msg == WEASEL_IPC_START_SESSION ? session_start_timeout_ms : 0);
    last_error_ = ERROR_SUCCESS;
    return result;
  } catch (DWORD error) {
    last_error_ = error;
    // Read-only / idempotent control operations can be recovered on the
    // same engine. A key, commit or other mutating operation with an
    // ambiguous acknowledgement must not be replayed or resumed blindly.
    switch (Msg) {
      case WEASEL_IPC_ECHO:
      case WEASEL_IPC_UPDATE_INPUT_POS:
      case WEASEL_IPC_FOCUS_IN:
      case WEASEL_IPC_FOCUS_OUT:
      case WEASEL_IPC_CLEAR_COMPOSITION:
      case WEASEL_IPC_END_SESSION:
        break;
      default:
        _RetireSession();
        break;
    }
    channel.Disconnect();
    _Backoff();
    return std::nullopt;
  }
}

LRESULT ClientImpl::_SendMessage(WEASEL_IPC_COMMAND Msg,
                                 DWORD wParam,
                                 DWORD lParam) {
  return _TrySendMessage(Msg, wParam, lParam).value_or(0);
}

Client::Client() : m_pImpl(new ClientImpl()) {}

Client::~Client() {
  if (m_pImpl)
    delete m_pImpl;
}

bool Client::Connect() {
  return m_pImpl->Connect();
}

void Client::Disconnect() {
  m_pImpl->Disconnect();
}

void Client::ShutdownServer() {
  m_pImpl->ShutdownServer();
}

bool Client::ProcessKeyEvent(KeyEvent const& keyEvent) {
  return m_pImpl->ProcessKeyEvent(keyEvent);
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

void Client::TrayCommand(UINT menuId) {
  m_pImpl->TrayCommand(menuId);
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
