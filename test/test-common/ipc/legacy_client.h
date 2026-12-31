#pragma once
#include <ipc/key_event.h>
#include <functional>
#include <string>
#include "legacy_protocol.h"
#include <pipe_channel.h>
#include <optional>

namespace weasel {

using legacy_response_handler = std::function<bool(LPWSTR, DWORD)>;

class LegacyClient {
 public:
  LegacyClient();
  explicit LegacyClient(std::wstring pipe_name);
  ~LegacyClient();

  bool connect();
  void disconnect();
  void shutdown_server();
  void start_session();
  void end_session();
  void start_maintenance();
  void end_maintenance();
  bool echo();
  bool has_session() const noexcept { return _Active(); }
  void abandon_input() noexcept;
  DWORD last_transport_error() const noexcept { return last_error_; }
  bool process_key_event(key_event const& keyEvent);
  bool commit_composition();
  bool clear_composition();
  bool select_candidate_on_current_page(size_t index);
  bool highlight_candidate_on_current_page(size_t index);
  bool change_page(bool backward);
  void update_input_position(RECT const& rc);
  void focus_in();
  void focus_out();
  void tray_command(UINT menuId);
  bool get_response_data(legacy_response_handler const& handler);

 protected:
  void _InitializeClientInfo();
  bool _WriteClientInfo();

  std::optional<LRESULT> _TrySendMessage(WEASEL_IPC_COMMAND Msg,
                                         DWORD wParam,
                                         DWORD lParam);
  LRESULT _SendMessage(WEASEL_IPC_COMMAND Msg, DWORD wParam, DWORD lParam);
  void _Backoff() noexcept;
  void _Recovered() noexcept;
  void _RetireSession() noexcept;

  bool _Active() const { return channel.Connected() && session_id != 0; }

 private:
  UINT session_id;
  UINT retired_session_id_ = 0;
  bool needs_reset_ = false;
  DWORD last_error_ = ERROR_SUCCESS;
  DWORD retry_delay_ms_ = 250;
  ULONGLONG retry_after_ = 0;
  std::wstring app_name;

  // The client and its session belong to a single TSF COM apartment.
  PipeChannel<PipeMessage> channel;
};

}  // namespace weasel