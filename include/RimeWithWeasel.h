#pragma once
#include <WeaselIPC.h>
#include <WeaselUI.h>
#include <map>
#include <string>
#include <memory>
#include <weasel_engine.h>
#include <weasel_engine_config.h>
#include <weasel_engine_runtime.h>
#include <weasel_session_registry.h>

#include <rime_api.h>

struct CaseInsensitiveCompare {
  bool operator()(const std::string& str1, const std::string& str2) const {
    std::string str1Lower, str2Lower;
    std::transform(str1.begin(), str1.end(), std::back_inserter(str1Lower),
                   [](char c) { return std::tolower(c); });
    std::transform(str2.begin(), str2.end(), std::back_inserter(str2Lower),
                   [](char c) { return std::tolower(c); });
    return str1Lower < str2Lower;
  }
};

typedef std::map<std::string, bool> AppOptions;
typedef std::map<std::string, AppOptions, CaseInsensitiveCompare>
    AppOptionsByAppName;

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
  void _UpdateUI(WeaselSessionId ipc_id);
  void _LoadSchemaSpecificSettings(WeaselSessionId ipc_id,
                                   const std::string& schema_id);
  void _LoadAppInlinePreeditSet(WeaselSessionId ipc_id,
                                bool ignore_app_name = false);
  bool _ShowMessage(weasel::Context& ctx, weasel::Status& status);
  bool _Respond(WeaselSessionId ipc_id, EatLine eat);
  void _ReadClientInfo(WeaselSessionId ipc_id, LPWSTR buffer);
  void _GetCandidateInfo(weasel::CandidateInfo& cinfo,
                         const WeaselContextView& ctx);
  void _GetStatus(weasel::Status& stat,
                  WeaselSessionId ipc_id,
                  weasel::Context& ctx);
  void _GetContext(weasel::Context& ctx, RimeSessionId session_id);
  void _UpdateShowNotifications(const WeaselConfig* config,
                                bool initialize = false);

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
    weasel_sessions_clear(m_sessions.get());
    m_session_styles.clear();
  }

  void _RefreshTrayIcon(RimeSessionId session_id);
  static void _UpdateUIStyle(const WeaselConfig*, weasel::UI*, bool);
  static bool _UpdateUIStyleColor(const WeaselConfig*,
                                  weasel::UIStyle&,
                                  const std::string& color = std::string());
  static void _LoadAppOptions(const WeaselConfig*, AppOptionsByAppName&);

  std::unique_ptr<WeaselEngine, decltype(&weasel_engine_free)> m_engine{
      nullptr, weasel_engine_free};
  std::unique_ptr<WeaselSessionRegistry, decltype(&weasel_sessions_free)>
      m_sessions{weasel_sessions_new(GetCurrentProcessId()),
                 weasel_sessions_free};
  AppOptionsByAppName m_app_options;
  weasel::UI* m_ui;  // reference
  bool m_disabled;
  std::string m_last_schema_id;
  std::string m_last_app_name;
  weasel::UIStyle m_base_style;
  std::map<std::string, bool> m_show_notifications;
  std::map<std::string, bool> m_show_notifications_base;
  std::function<void(bool)> _UpdateUICallback;

  // Windows-only presentation, keyed by the Rust registry's IPC IDs.
  std::map<WeaselSessionId, weasel::UIStyle> m_session_styles;
  bool m_current_dark_mode;
  bool m_adding_session = false;
  int m_show_notifications_time;
  const wchar_t* m_deploy_start;
  const wchar_t* m_deploy_success;
  const wchar_t* m_deploy_failure;
};
