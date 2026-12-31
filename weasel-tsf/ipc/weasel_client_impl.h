#pragma once
#include <ipc/client.h>
#include <weasel_ipc_client_bridge.h>

namespace weasel {

// Thin ownership adapter for the still-native TSF boundary. All connection,
// session, deadline and retry policy lives in weasel-ipc.
class ClientImpl {
 public:
  ClientImpl();
  explicit ClientImpl(std::wstring pipe_name);
  ~ClientImpl() = default;

  bool Connect();
  void Disconnect();
  void ShutdownServer();
  void StartSession();
  void EndSession();
  void StartMaintenance();
  void EndMaintenance();
  bool Echo();
  bool has_session() const noexcept;
  void AbandonInput() noexcept;
  DWORD last_transport_error() const noexcept;
  bool ProcessKeyEvent(key_event const& key_event);
  bool CommitComposition();
  bool ClearComposition();
  bool SelectCandidateOnCurrentPage(size_t index);
  bool HighlightCandidateOnCurrentPage(size_t index);
  bool ChangePage(bool backward);
  void UpdateInputPosition(RECT const& rc);
  void FocusIn();
  void FocusOut();
  void TrayCommand(UINT menu_id);
  bool GetResponseData(ResponseHandler const& handler);

 private:
  rust::Box<ipc_data::SessionClient> client_;
};

}  // namespace weasel
