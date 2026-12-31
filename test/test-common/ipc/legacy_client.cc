#include <windows.h>
#include "legacy_protocol.h"
#include "legacy_client.h"

import std;
import weasel.tsf.ipc_client;
import weasel.text;

using namespace weasel;

LegacyClient::LegacyClient() : LegacyClient(get_pipe_name()) {}

LegacyClient::LegacyClient(std::wstring pipe_name)
    : session_id(0), channel(std::move(pipe_name)) {
  _InitializeClientInfo();
}

LegacyClient::~LegacyClient() {
  if (channel.Connected())
    disconnect();
}

void LegacyClient::_InitializeClientInfo() {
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

bool LegacyClient::connect() {
  if (::GetTickCount64() < retry_after_)
    return false;
  if (!channel.Connect()) {
    last_error_ = ERROR_PIPE_NOT_CONNECTED;
    _Backoff();
    return false;
  }
  return true;
}

void LegacyClient::disconnect() {
  if (_Active())
    end_session();
  session_id = 0;
  retired_session_id_ = 0;
  needs_reset_ = false;
  channel.Disconnect();
  _Recovered();
}

void LegacyClient::shutdown_server() {
  _SendMessage(WEASEL_IPC_SHUTDOWN_SERVER, 0, 0);
}

bool LegacyClient::process_key_event(key_event const& keyEvent) {
  if (!_Active())
    return false;

  LRESULT ret =
      _SendMessage(WEASEL_IPC_PROCESS_KEY_EVENT, keyEvent.packed(), session_id);
  // A real key dispatch includes its state snapshot even when not eaten.
  // Header-only zero indicates the session became unavailable after echo.
  if (ret == 0 && session_id != 0 && !channel.has_response_data()) {
    _RetireSession();
    channel.Disconnect();
    _Backoff();
  }
  return ret != 0;
}

bool LegacyClient::commit_composition() {
  if (!_Active())
    return false;

  LRESULT ret = _SendMessage(WEASEL_IPC_COMMIT_COMPOSITION, 0, session_id);
  return ret != 0;
}

bool LegacyClient::clear_composition() {
  if (!_Active())
    return false;

  LRESULT ret = _SendMessage(WEASEL_IPC_CLEAR_COMPOSITION, 0, session_id);
  return ret != 0;
}

bool LegacyClient::select_candidate_on_current_page(size_t index) {
  if (!_Active())
    return false;
  LRESULT ret = _SendMessage(WEASEL_IPC_SELECT_CANDIDATE_ON_CURRENT_PAGE, index,
                             session_id);
  return ret != 0;
}

bool LegacyClient::highlight_candidate_on_current_page(size_t index) {
  if (!_Active())
    return false;
  LRESULT ret = _SendMessage(WEASEL_IPC_HIGHLIGHT_CANDIDATE_ON_CURRENT_PAGE,
                             index, session_id);
  return ret != 0;
}

bool LegacyClient::change_page(bool backward) {
  if (!_Active())
    return false;
  LRESULT ret = _SendMessage(WEASEL_IPC_CHANGE_PAGE, backward, session_id);
  return ret != 0;
}

void LegacyClient::update_input_position(RECT const& rc) {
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

void LegacyClient::focus_in() {
  if (!_Active())
    return;
  DWORD client_caps = 0; /* TODO */
  _SendMessage(WEASEL_IPC_FOCUS_IN, client_caps, session_id);
}

void LegacyClient::focus_out() {
  if (!_Active())
    return;
  _SendMessage(WEASEL_IPC_FOCUS_OUT, 0, session_id);
}

void LegacyClient::tray_command(UINT menuId) {
  _SendMessage(WEASEL_IPC_TRAY_COMMAND, menuId, session_id);
}

void LegacyClient::start_session() {
  if (::GetTickCount64() < retry_after_ || !channel.Connected())
    return;
  // A read-only timeout says nothing about session liveness. Probe the
  // previous identity before allocating another expensive engine.
  if (session_id) {
    if (echo() || session_id || ::GetTickCount64() < retry_after_)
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

void LegacyClient::end_session() {
  _SendMessage(WEASEL_IPC_END_SESSION, 0, session_id);
  session_id = 0;
  needs_reset_ = false;
}

void LegacyClient::start_maintenance() {
  _SendMessage(WEASEL_IPC_START_MAINTENANCE, 0, 0);
  session_id = 0;
}

void LegacyClient::end_maintenance() {
  _SendMessage(WEASEL_IPC_END_MAINTENANCE, 0, 0);
  session_id = 0;
}

bool LegacyClient::echo() {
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

bool LegacyClient::get_response_data(legacy_response_handler const& handler) {
  if (!handler) {
    return false;
  }

  return channel.HandleResponseData(handler);
}

bool LegacyClient::_WriteClientInfo() {
  channel << L"action=session\n";
  channel << L"session.client_app=" << app_name.c_str() << L"\n";
  channel << L"session.client_type=tsf\n";
  channel << L".\n";
  return true;
}

void LegacyClient::_Backoff() noexcept {
  retry_after_ = ::GetTickCount64() + retry_delay_ms_;
  retry_delay_ms_ = min(retry_delay_ms_ * 2, 1000u);
}

void LegacyClient::_Recovered() noexcept {
  retry_after_ = 0;
  retry_delay_ms_ = 250;
}

void LegacyClient::_RetireSession() noexcept {
  if (session_id)
    retired_session_id_ = session_id;
  session_id = 0;
  needs_reset_ = false;
}

void LegacyClient::abandon_input() noexcept {
  if (session_id)
    needs_reset_ = true;
}

std::optional<LRESULT> LegacyClient::_TrySendMessage(WEASEL_IPC_COMMAND Msg,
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

LRESULT LegacyClient::_SendMessage(WEASEL_IPC_COMMAND Msg,
                                   DWORD wParam,
                                   DWORD lParam) {
  return _TrySendMessage(Msg, wParam, lParam).value_or(0);
}
