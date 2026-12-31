#pragma once
#include <ipc/key_event.h>
#include <functional>
#include <string>
#include "legacy_protocol.h"
#include <PipeChannel.h>
#include <optional>

namespace weasel {

using legacy_response_handler = std::function<bool(LPWSTR, DWORD)>;

class LegacyClient {
 public:
  LegacyClient();
  explicit LegacyClient(std::wstring pipe_name);
  ~LegacyClient();

  bool Connect();
  void Disconnect();
  void ShutdownServer();
  void StartSession();
  void EndSession();
  void StartMaintenance();
  void EndMaintenance();
  bool Echo();
  bool has_session() const noexcept { return _Active(); }
  void AbandonInput() noexcept;
  DWORD last_transport_error() const noexcept { return last_error_; }
  bool ProcessKeyEvent(key_event const& keyEvent);
  bool CommitComposition();
  bool ClearComposition();
  bool SelectCandidateOnCurrentPage(size_t index);
  bool HighlightCandidateOnCurrentPage(size_t index);
  bool ChangePage(bool backward);
  void UpdateInputPosition(RECT const& rc);
  void FocusIn();
  void FocusOut();
  void TrayCommand(UINT menuId);
  bool GetResponseData(legacy_response_handler const& handler);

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