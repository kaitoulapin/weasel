#pragma once
#include <WeaselIPC.h>
#include <WeaselUI.h>
#include <map>
#include <string>
#include <memory>
#include <weasel_engine.h>
#include <weasel_engine_config.h>
#include <weasel_engine_dispatch.h>
#include <weasel_engine_policy.h>
#include <weasel_engine_presentation.h>
#include <weasel_engine_runtime.h>
#include <weasel_engine_service.h>
#include <weasel_session_registry.h>

#include <rime_api.h>

typedef DWORD WeaselSessionId;

void LoadWeaselUIStyle(RimeConfig* config,
                       weasel::UIStyle& style,
                       bool initialize = true,
                       const std::string& color_scheme = std::string());

class RimeWithWeaselHandler : public weasel::RequestHandler {
 public:
  RimeWithWeaselHandler(weasel::UI* ui);
  virtual ~RimeWithWeaselHandler();
  virtual void Initialize();
  virtual void Finalize();
  virtual DWORD FindSession(WeaselSessionId ipc_id);
  virtual DWORD AddSession(LPWSTR buffer, EatLine eat = 0);
  virtual DWORD RemoveSession(WeaselSessionId ipc_id);
  virtual BOOL ProcessKeyEvent(weasel::KeyEvent keyEvent,
                               WeaselSessionId ipc_id,
                               EatLine eat);
  virtual void CommitComposition(WeaselSessionId ipc_id);
  virtual void ClearComposition(WeaselSessionId ipc_id);
  virtual void SelectCandidateOnCurrentPage(size_t index,
                                            WeaselSessionId ipc_id);
  virtual bool HighlightCandidateOnCurrentPage(size_t index,
                                               WeaselSessionId ipc_id,
                                               EatLine eat);
  virtual bool ChangePage(bool backward, WeaselSessionId ipc_id, EatLine eat);
  virtual void FocusIn(DWORD param, WeaselSessionId ipc_id);
  virtual void FocusOut(DWORD param, WeaselSessionId ipc_id);
  virtual void UpdateInputPosition(RECT const& rc, WeaselSessionId ipc_id);
  virtual void StartMaintenance();
  virtual void EndMaintenance();
  virtual void SetOption(WeaselSessionId ipc_id,
                         const std::string& opt,
                         bool val);
  virtual void UpdateColorTheme(BOOL darkMode);

  void OnUpdateUI(std::function<void(bool)> const& cb);

 private:
  void _Setup();
  bool _IsDeployerRunning();
  bool _InitializeService(bool resume_only);
  bool _IsDisabled() const {
    return m_service_state != WeaselServiceState::Ready;
  }
  void _UpdateUI(WeaselSessionId ipc_id, bool adding = false);
  void _LoadSchemaSpecificSettings(WeaselSessionId ipc_id,
                                   const char* schema_id);
  void _LoadAppInlinePreeditSet(WeaselSessionId ipc_id,
                                bool ignore_app_name = false);
  bool _ShowMessage(weasel::Context& ctx, weasel::Status& status, bool adding);
  bool _Respond(WeaselSessionId ipc_id, EatLine eat);
  bool _Dispatch(const WeaselDispatchRequest&, EatLine eat = 0);
  void _ReadClientInfo(WeaselSessionId ipc_id, LPWSTR buffer);
  void _GetStatus(weasel::Status& stat,
                  WeaselSessionId ipc_id,
                  RimeSessionId session_id,
                  weasel::Context& ctx);
  void _RefreshSessionStyle(WeaselSessionId ipc_id, bool created);

  void _UpdateInlinePreeditStatus(WeaselSessionId ipc_id);

  RimeSessionId to_session_id(WeaselSessionId id) const {
    return weasel_sessions_lookup(m_sessions.get(), id);
  }
  weasel::UIStyle& get_session_style(WeaselSessionId id) {
    return m_session_styles[id];
  }
  WeaselSessionId active_session() const {
    return weasel_sessions_active(m_sessions.get());
  }
  void set_active_session(WeaselSessionId id) {
    weasel_sessions_set_active(m_sessions.get(), id);
  }
  void clear_sessions() {
    weasel_sessions_clear(m_sessions.get(), m_engine.get());
    m_session_styles.clear();
  }

  void _RefreshTrayIcon(RimeSessionId session_id);
  void _LoadBaseStyle(const WeaselConfig*, bool dark);
  void _ApplyBaseLayer(const WeaselConfig*, WeaselStyleLayer, const char*);

  std::unique_ptr<WeaselEngine, decltype(&weasel_engine_free)> m_engine{
      nullptr, weasel_engine_free};
  std::unique_ptr<WeaselSessionRegistry, decltype(&weasel_sessions_free)>
      m_sessions{weasel_sessions_new(GetCurrentProcessId()),
                 weasel_sessions_free};
  std::unique_ptr<WeaselEnginePolicy, decltype(&weasel_policy_free)> m_policy{
      weasel_policy_new(), weasel_policy_free};
  weasel::UI* m_ui;  // reference
  // Snapshot of the Rust lifecycle result: no extra FFI on input hot paths.
  WeaselServiceState m_service_state = WeaselServiceState::Stopped;
  weasel::UIStyle m_base_style;
  std::function<void(bool)> _UpdateUICallback;

  // Windows-only presentation, keyed by the Rust registry's IPC IDs.
  std::map<WeaselSessionId, weasel::UIStyle> m_session_styles;
  std::unique_ptr<WeaselPresentation, decltype(&weasel_presentation_free)>
      m_presentation{weasel_presentation_new(), weasel_presentation_free};
  const wchar_t* m_deploy_start;
  const wchar_t* m_deploy_success;
  const wchar_t* m_deploy_failure;
};
