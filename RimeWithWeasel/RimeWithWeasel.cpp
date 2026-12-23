#include "stdafx.h"
#include <spanstream>
#include <RimeWithWeasel.h>
#include <weasel_engine_snapshot.h>
#include <weasel_engine_config.h>
#include <WeaselConstants.h>
#include <WeaselStyleColor.h>
#include <WeaselUtility.h>
#include <WeaselNativeLocalization.h>

#include <filesystem>
#include <map>
#include <array>
#include <vector>
#include <regex>
#include <stdexcept>
#include <rime_api.h>

import weasel.text;

#define TRANSPARENT_COLOR 0x00000000

using namespace weasel;

static RimeApi* rime_api;
WeaselSessionId _GenerateNewWeaselSessionId(SessionStatusMap sm, DWORD pid) {
  if (sm.empty())
    return (WeaselSessionId)(pid + 1);
  return (WeaselSessionId)(sm.rbegin()->first + 1);
}

RimeWithWeaselHandler::RimeWithWeaselHandler(UI* ui)
    : m_ui(ui),
      m_active_session(0),
      m_disabled(true),
      m_current_dark_mode(false),
      m_global_ascii_mode(false),
      m_show_notifications_time(1200),
      _UpdateUICallback(NULL) {
  // Resolve static deploy notifications once, never while processing keys.
  const auto language = NativeUiLanguage();
  m_deploy_start = NativeText(language, NativeMessage::DeployStart);
  m_deploy_success = NativeText(language, NativeMessage::DeploySuccess);
  m_deploy_failure = NativeText(language, NativeMessage::DeployFailure);
  LOG(INFO) << "constructing RimeWithWeaselHandler";
  m_ui->InServer() = true;
  rime_api = rime_get_api();
  assert(rime_api);
  m_engine.reset(weasel_engine_new(rime_api));
  if (!m_engine)
    throw std::runtime_error("Incompatible librime session API");
  m_pid = GetCurrentProcessId();
  uint16_t msbit = 0;
  for (auto i = 31; i >= 0; i--) {
    if (m_pid & (1 << i)) {
      msbit = i;
      break;
    }
  }
  m_pid = (m_pid << (31 - msbit));
  LOG(INFO) << "setting up Rime traits";
  _Setup();
  LOG(INFO) << "RimeWithWeaselHandler constructed";
}

RimeWithWeaselHandler::~RimeWithWeaselHandler() {
  m_show_notifications.clear();
  m_session_status_map.clear();
  m_app_options.clear();
}

bool add_session = false;
static void _UpdateUIStyle(const WeaselConfig* config, UI* ui, bool initialize);
static bool _UpdateUIStyleColor(const WeaselConfig* config,
                                UIStyle& style,
                                const std::string& color = std::string());
void _LoadAppOptions(const WeaselConfig* config,
                     AppOptionsByAppName& app_options);

void _RefreshTrayIcon(const WeaselEngine* engine,
                      RimeSessionId session_id,
                      const std::function<void(bool)>& callback) {
  if (!callback)
    return;
  char app_name[256] = {};
  const bool found = weasel_engine_get_property(
      engine, session_id, "client_app", app_name, sizeof(app_name) - 1);
  // Preserve the Explorer delay without creating an unmanaged worker thread.
  callback(!found || u8tow(app_name) == L"explorer.exe");
}

void RimeWithWeaselHandler::_Setup() {
  RIME_STRUCT(RimeTraits, weasel_traits);
  std::string shared_dir = wtou8(WeaselSharedDataPath().wstring());
  std::string user_dir = wtou8(WeaselUserDataPath().wstring());
  weasel_traits.shared_data_dir = shared_dir.c_str();
  weasel_traits.user_data_dir = user_dir.c_str();
  weasel_traits.prebuilt_data_dir = weasel_traits.shared_data_dir;
  std::string distribution_name = wtou8(get_weasel_ime_name());
  weasel_traits.distribution_name = distribution_name.c_str();
  weasel_traits.distribution_code_name = WEASEL_CODE_NAME;
  weasel_traits.distribution_version = WEASEL_VERSION;
  weasel_traits.app_name = "rime.weasel";
  std::string log_dir = wtou8(WeaselLogPath().wstring());
  weasel_traits.log_dir = log_dir.c_str();
  rime_api->setup(&weasel_traits);
  rime_api->set_notification_handler(&RimeWithWeaselHandler::OnNotify, this);
}

void RimeWithWeaselHandler::Initialize() {
  m_disabled = _IsDeployerRunning();
  if (m_disabled) {
    return;
  }

  LOG(INFO) << "Initializing la rime.";
  LOG(INFO) << "calling rime_api->initialize";
  rime_api->initialize(NULL);
  LOG(INFO) << "starting Rime maintenance";
  if (rime_api->start_maintenance(/*full_check = */ False)) {
    m_disabled = true;
    LOG(INFO) << "waiting for Rime maintenance";
    rime_api->join_maintenance_thread();
  }

  auto config = engine::OpenConfig(m_engine.get(), "weasel");
  if (config) {
    if (m_ui) {
      _UpdateUIStyle(config.get(), m_ui, true);
      _UpdateShowNotifications(config.get(), true);
      m_current_dark_mode = IsUserDarkMode();
      if (m_current_dark_mode) {
        const int BUF_SIZE = 255;
        char buffer[BUF_SIZE + 1] = {0};
        if (weasel_engine_config_string(config.get(), "style/color_scheme_dark",
                                        buffer, BUF_SIZE)) {
          std::string color_name(buffer);
          _UpdateUIStyleColor(config.get(), m_ui->style(), color_name);
        }
      }
      m_base_style = m_ui->style();
      // Warm up UI resources with finalized style to avoid first-show latency.
      m_ui->Refresh();
      m_ui->Hide();
    }
    Bool global_ascii = false;
    if (weasel_engine_config_bool(config.get(), "global_ascii", &global_ascii))
      m_global_ascii_mode = !!global_ascii;
    if (!weasel_engine_config_int(config.get(), "show_notifications_time",
                                  &m_show_notifications_time))
      m_show_notifications_time = 1200;
    _LoadAppOptions(config.get(), m_app_options);
    config.reset();
  }
  m_last_schema_id.clear();
}

void RimeWithWeaselHandler::Finalize() {
  m_active_session = 0;
  m_disabled = true;
  m_session_status_map.clear();
  LOG(INFO) << "Finalizing la rime.";
  rime_api->finalize();
}

DWORD RimeWithWeaselHandler::FindSession(WeaselSessionId ipc_id) {
  if (m_disabled)
    return 0;
  Bool found = weasel_engine_find(m_engine.get(), to_session_id(ipc_id));
  DLOG(INFO) << "Find session: session_id = " << to_session_id(ipc_id)
             << ", found = " << found;
  return found ? (ipc_id) : 0;
}

DWORD RimeWithWeaselHandler::AddSession(LPWSTR buffer, EatLine eat) {
  if (m_disabled) {
    DLOG(INFO) << "Trying to resume service.";
    EndMaintenance();
    if (m_disabled)
      return 0;
  }
  RimeSessionId session_id =
      (RimeSessionId)weasel_engine_create(m_engine.get());
  if (m_global_ascii_mode) {
    for (const auto& pair : m_session_status_map) {
      if (pair.first) {
        weasel_engine_set_option(m_engine.get(), session_id, "ascii_mode",
                                 !!pair.second.ascii_mode);
        break;
      }
    }
  }

  WeaselSessionId ipc_id =
      _GenerateNewWeaselSessionId(m_session_status_map, m_pid);
  DLOG(INFO) << "Add session: created session_id = " << session_id
             << ", ipc_id = " << ipc_id;
  SessionStatus& session_status = new_session_status(ipc_id);
  session_status.style = m_base_style;
  session_status.session_id = session_id;
  _ReadClientInfo(ipc_id, buffer);

  engine::WithStatus(
      m_engine.get(), session_id, [&](const WeaselStatusView& status) {
        std::string schema_id = status.schema_id ? status.schema_id : "";
        m_last_schema_id = schema_id;
        _LoadSchemaSpecificSettings(ipc_id, schema_id);
        _LoadAppInlinePreeditSet(ipc_id, true);
        _UpdateInlinePreeditStatus(ipc_id);
        _RefreshTrayIcon(m_engine.get(), session_id, _UpdateUICallback);
        session_status.ascii_mode = !!status.ascii_mode;
        session_status.__synced = false;
      });
  m_ui->style() = session_status.style;
  // show session's welcome message :-) if any
  if (eat) {
    _Respond(ipc_id, eat);
  }
  add_session = true;
  _UpdateUI(ipc_id);
  add_session = false;
  m_active_session = ipc_id;
  return ipc_id;
}

DWORD RimeWithWeaselHandler::RemoveSession(WeaselSessionId ipc_id) {
  if (m_ui)
    m_ui->Hide();
  if (m_disabled)
    return 0;
  DLOG(INFO) << "Remove session: session_id = " << to_session_id(ipc_id);
  // TODO: force committing? otherwise current composition would be lost
  weasel_engine_destroy(m_engine.get(), to_session_id(ipc_id));
  m_session_status_map.erase(ipc_id);
  m_active_session = 0;
  return 0;
}

void RimeWithWeaselHandler::UpdateColorTheme(BOOL darkMode) {
  if (m_disabled || !m_ui)
    return;
  auto config = engine::OpenConfig(m_engine.get(), "weasel");
  if (config) {
    if (m_ui) {
      _UpdateUIStyle(config.get(), m_ui, true);
      m_current_dark_mode = darkMode;
      if (darkMode) {
        const int BUF_SIZE = 255;
        char buffer[BUF_SIZE + 1] = {0};
        if (weasel_engine_config_string(config.get(), "style/color_scheme_dark",
                                        buffer, BUF_SIZE)) {
          std::string color_name(buffer);
          _UpdateUIStyleColor(config.get(), m_ui->style(), color_name);
        }
      }
      m_base_style = m_ui->style();
    }
    config.reset();
  }

  for (auto& pair : m_session_status_map) {
    engine::WithStatus(m_engine.get(), to_session_id(pair.first),
                       [&](const WeaselStatusView& status) {
                         pair.second.style = m_base_style;
                         if (status.schema_id)
                           _LoadSchemaSpecificSettings(pair.first,
                                                       status.schema_id);
                         _LoadAppInlinePreeditSet(pair.first, true);
                         _UpdateInlinePreeditStatus(pair.first);
                         pair.second.ascii_mode = !!status.ascii_mode;
                         pair.second.__synced = false;
                       });
  }
  const auto active = m_session_status_map.find(m_active_session);
  m_ui->style() = active == m_session_status_map.end() ? m_base_style
                                                       : active->second.style;
  if (m_ui->IsShown())
    m_ui->Refresh();
}

BOOL RimeWithWeaselHandler::ProcessKeyEvent(KeyEvent keyEvent,
                                            WeaselSessionId ipc_id,
                                            EatLine eat) {
  DLOG(INFO) << "Process key event: keycode = " << keyEvent.keycode
             << ", mask = " << keyEvent.mask << ", ipc_id = " << ipc_id;
  if (m_disabled)
    return FALSE;
  RimeSessionId session_id = to_session_id(ipc_id);
  Bool handled = weasel_engine_process_key(m_engine.get(), session_id,
                                           keyEvent.keycode, keyEvent.mask);
  _Respond(ipc_id, eat);
  _UpdateUI(ipc_id);
  m_active_session = ipc_id;
  return (BOOL)handled;
}

void RimeWithWeaselHandler::CommitComposition(WeaselSessionId ipc_id) {
  DLOG(INFO) << "Commit composition: ipc_id = " << ipc_id;
  if (m_disabled)
    return;
  weasel_engine_commit(m_engine.get(), to_session_id(ipc_id));
  _UpdateUI(ipc_id);
  m_active_session = ipc_id;
}

void RimeWithWeaselHandler::ClearComposition(WeaselSessionId ipc_id) {
  DLOG(INFO) << "Clear composition: ipc_id = " << ipc_id;
  if (m_disabled)
    return;
  weasel_engine_clear(m_engine.get(), to_session_id(ipc_id));
  _UpdateUI(ipc_id);
  m_active_session = ipc_id;
}

void RimeWithWeaselHandler::SelectCandidateOnCurrentPage(
    size_t index,
    WeaselSessionId ipc_id) {
  DLOG(INFO) << "select candidate on current page, ipc_id = " << ipc_id
             << ", index = " << index;
  if (m_disabled)
    return;
  weasel_engine_select(m_engine.get(), to_session_id(ipc_id), index);
}

bool RimeWithWeaselHandler::HighlightCandidateOnCurrentPage(
    size_t index,
    WeaselSessionId ipc_id,
    EatLine eat) {
  DLOG(INFO) << "highlight candidate on current page, ipc_id = " << ipc_id
             << ", index = " << index;
  bool res =
      weasel_engine_highlight(m_engine.get(), to_session_id(ipc_id), index);
  _Respond(ipc_id, eat);
  _UpdateUI(ipc_id);
  return res;
}

bool RimeWithWeaselHandler::ChangePage(bool backward,
                                       WeaselSessionId ipc_id,
                                       EatLine eat) {
  DLOG(INFO) << "change page, ipc_id = " << ipc_id
             << (backward ? "backward" : "foreward");
  bool res = weasel_engine_change_page(m_engine.get(), to_session_id(ipc_id),
                                       backward);
  _Respond(ipc_id, eat);
  _UpdateUI(ipc_id);
  return res;
}

void RimeWithWeaselHandler::FocusIn(DWORD client_caps, WeaselSessionId ipc_id) {
  DLOG(INFO) << "Focus in: ipc_id = " << ipc_id
             << ", client_caps = " << client_caps;
  if (m_disabled)
    return;
  _UpdateUI(ipc_id);
  m_active_session = ipc_id;
}

void RimeWithWeaselHandler::FocusOut(DWORD param, WeaselSessionId ipc_id) {
  DLOG(INFO) << "Focus out: ipc_id = " << ipc_id;
  if (m_ui)
    m_ui->Hide();
  m_active_session = 0;
  if (!m_disabled)
    weasel_engine_cleanup_stale_sessions(m_engine.get());
}

void RimeWithWeaselHandler::UpdateInputPosition(RECT const& rc,
                                                WeaselSessionId ipc_id) {
  DLOG(INFO) << "Update input position: (" << rc.left << ", " << rc.top
             << "), ipc_id = " << ipc_id
             << ", m_active_session = " << m_active_session;
  if (m_ui)
    m_ui->UpdateInputPosition(rc);
  if (m_disabled)
    return;
  if (m_active_session != ipc_id) {
    _UpdateUI(ipc_id);
    m_active_session = ipc_id;
  }
}

std::string RimeWithWeaselHandler::m_message_type;
std::string RimeWithWeaselHandler::m_message_value;
std::string RimeWithWeaselHandler::m_message_label;
std::string RimeWithWeaselHandler::m_option_name;
std::mutex RimeWithWeaselHandler::m_notifier_mutex;

void RimeWithWeaselHandler::OnNotify(void* context_object,
                                     uintptr_t session_id,
                                     const char* message_type,
                                     const char* message_value) {
  // may be running in a thread when deploying rime
  RimeWithWeaselHandler* self =
      reinterpret_cast<RimeWithWeaselHandler*>(context_object);
  if (!self || !message_type || !message_value)
    return;
  std::lock_guard<std::mutex> lock(m_notifier_mutex);
  m_message_type = message_type;
  m_message_value = message_value;
  if (RIME_API_AVAILABLE(rime_api, get_state_label) &&
      !strcmp(message_type, "option")) {
    Bool state = message_value[0] != '!';
    const char* option_name = message_value + !state;
    m_option_name = option_name;
    const char* state_label =
        rime_api->get_state_label(session_id, option_name, state);
    if (state_label) {
      m_message_label = std::string(state_label);
    }
  }
}

void RimeWithWeaselHandler::_ReadClientInfo(WeaselSessionId ipc_id,
                                            LPWSTR buffer) {
  std::string app_name;
  // parse request text
  std::wispanstream bs(std::span{buffer, WEASEL_IPC_BUFFER_LENGTH});
  std::wstring line;
  while (bs.good()) {
    std::getline(bs, line);
    if (!bs.good())
      break;
    // file ends
    if (line == L".")
      break;
    const std::wstring kClientAppKey = L"session.client_app=";
    if (line.starts_with(kClientAppKey)) {
      std::wstring lwr = line;
      to_lower(lwr);
      app_name = wtou8(lwr.substr(kClientAppKey.length()));
    }
  }
  SessionStatus& session_status = get_session_status(ipc_id);
  RimeSessionId session_id = session_status.session_id;
  // set app specific options
  if (!app_name.empty()) {
    weasel_engine_set_property(m_engine.get(), session_id, "client_app",
                               app_name.c_str());

    auto it = m_app_options.find(app_name);
    if (it != m_app_options.end()) {
      AppOptions& options(m_app_options[it->first]);
      for (const auto& pair : options) {
        DLOG(INFO) << "set app option: " << pair.first << " = " << pair.second;
        weasel_engine_set_option(m_engine.get(), session_id, pair.first.c_str(),
                                 Bool(pair.second));
      }
    }
  }
  // inline preedit
  bool inline_preedit = session_status.style.inline_preedit;
  weasel_engine_set_option(m_engine.get(), session_id, "inline_preedit",
                           Bool(inline_preedit));
  // show soft cursor on weasel panel but not inline
  weasel_engine_set_option(m_engine.get(), session_id, "soft_cursor",
                           Bool(!inline_preedit));
}

void RimeWithWeaselHandler::_GetCandidateInfo(CandidateInfo& cinfo,
                                              const WeaselContextView& ctx) {
  cinfo.candies.resize(ctx.num_candidates);
  cinfo.comments.resize(ctx.num_candidates);
  cinfo.labels.resize(ctx.num_candidates);
  for (size_t i = 0; i < ctx.num_candidates; ++i) {
    WeaselCandidateView candidate{};
    if (!weasel_engine_candidate_at(&ctx, i, &candidate))
      continue;
    cinfo.candies[i].str =
        escape_string(u8tow(candidate.text ? candidate.text : ""));
    if (candidate.comment)
      cinfo.comments[i].str = escape_string(u8tow(candidate.comment));
    cinfo.labels[i].str =
        candidate.label ? escape_string(u8tow(candidate.label))
                        : escape_string(std::wstring(
                              1, static_cast<wchar_t>(candidate.label_unit)));
  }
  cinfo.highlighted = ctx.highlighted;
  cinfo.currentPage = ctx.page_no;
  cinfo.is_last_page = ctx.is_last_page;
}

void RimeWithWeaselHandler::StartMaintenance() {
  m_session_status_map.clear();
  Finalize();
  _UpdateUI(0);
}

void RimeWithWeaselHandler::EndMaintenance() {
  if (m_disabled) {
    Initialize();
    _UpdateUI(0);
  }
  m_session_status_map.clear();
}

void RimeWithWeaselHandler::SetOption(WeaselSessionId ipc_id,
                                      const std::string& opt,
                                      bool val) {
  // from no-session client, not actual typing session
  if (!ipc_id) {
    if (m_global_ascii_mode && opt == "ascii_mode") {
      for (auto& pair : m_session_status_map)
        weasel_engine_set_option(m_engine.get(), to_session_id(pair.first),
                                 "ascii_mode", val);
    } else {
      weasel_engine_set_option(m_engine.get(), to_session_id(m_active_session),
                               opt.c_str(), val);
    }
  } else {
    weasel_engine_set_option(m_engine.get(), to_session_id(ipc_id), opt.c_str(),
                             val);
  }
  // refresh UI (and tray icon) so the option change takes effect immediately,
  // e.g. when toggling ascii_mode from the TSF language bar
  _UpdateUI(ipc_id ? ipc_id : m_active_session);
}

void RimeWithWeaselHandler::OnUpdateUI(std::function<void(bool)> const& cb) {
  _UpdateUICallback = cb;
}

bool RimeWithWeaselHandler::_IsDeployerRunning() {
  HANDLE hMutex = CreateMutex(NULL, TRUE, L"WeaselDeployerMutex");
  bool deployer_detected = hMutex && GetLastError() == ERROR_ALREADY_EXISTS;
  if (hMutex) {
    CloseHandle(hMutex);
  }
  return deployer_detected;
}

void RimeWithWeaselHandler::_UpdateUI(WeaselSessionId ipc_id) {
  // if m_ui nullptr, _UpdateUI meaningless
  if (!m_ui)
    return;

  Status& weasel_status = m_ui->status();
  Context weasel_context;

  RimeSessionId session_id = to_session_id(ipc_id);

  if (ipc_id == 0)
    weasel_status.disabled = m_disabled;

  _GetStatus(weasel_status, ipc_id, weasel_context);

  SessionStatus& session_status = get_session_status(ipc_id);
  if (weasel_engine_option(m_engine.get(), session_id, "inline_preedit"))
    session_status.style.client_caps |= INLINE_PREEDIT_CAPABLE;
  else
    session_status.style.client_caps &= ~INLINE_PREEDIT_CAPABLE;

  if (!_ShowMessage(weasel_context, weasel_status)) {
    m_ui->Hide();
    m_ui->Update(weasel_context, weasel_status);
  }

  _RefreshTrayIcon(m_engine.get(), session_id, _UpdateUICallback);

  {
    std::lock_guard<std::mutex> lock(m_notifier_mutex);
    m_message_type.clear();
    m_message_value.clear();
    m_message_label.clear();
    m_option_name.clear();
  }
}

void RimeWithWeaselHandler::_LoadSchemaSpecificSettings(
    WeaselSessionId ipc_id,
    const std::string& schema_id) {
  if (!m_ui)
    return;
  auto config = engine::OpenSchema(m_engine.get(), schema_id.c_str());
  if (!config)
    return;
  _UpdateShowNotifications(config.get());
  m_ui->style() = m_base_style;
  _UpdateUIStyle(config.get(), m_ui, false);
  SessionStatus& session_status = get_session_status(ipc_id);
  session_status.style = m_ui->style();
  UIStyle& style = session_status.style;
  // load schema color style config
  const int BUF_SIZE = 255;
  char buffer[BUF_SIZE + 1] = {0};
  const auto update_color_scheme = [&]() {
    std::string color_name(buffer);
    if (weasel_engine_config_is_map(
            config.get(), ("preset_color_schemes/" + color_name).c_str())) {
      _UpdateUIStyleColor(config.get(), style, color_name);
    } else {
      auto weaselconfig = engine::OpenConfig(m_engine.get(), "weasel");
      if (weaselconfig) {
        _UpdateUIStyleColor(weaselconfig.get(), style, color_name);
        weaselconfig.reset();
      }
    }
  };
  const char* key =
      m_current_dark_mode ? "style/color_scheme_dark" : "style/color_scheme";
  if (weasel_engine_config_string(config.get(), key, buffer, BUF_SIZE))
    update_color_scheme();
  // load schema icon start
  {
    const auto load_icon = [](const WeaselConfig* config, const char* key1,
                              const char* key2) {
      const auto user_dir = WeaselUserDataPath();
      const auto shared_dir = WeaselSharedDataPath();
      const int BUF_SIZE = 255;
      char buffer[BUF_SIZE + 1] = {0};
      if (weasel_engine_config_string(config, key1, buffer, BUF_SIZE) ||
          (key2 != NULL &&
           weasel_engine_config_string(config, key2, buffer, BUF_SIZE))) {
        auto resource = u8tow(buffer);
        if (fs::is_regular_file(user_dir / resource))
          return (user_dir / resource).wstring();
        else if (fs::is_regular_file(shared_dir / resource))
          return (shared_dir / resource).wstring();
      }
      return std::wstring();
    };
    style.current_zhung_icon =
        load_icon(config.get(), "schema/icon", "schema/zhung_icon");
    style.current_ascii_icon =
        load_icon(config.get(), "schema/ascii_icon", NULL);
    style.current_full_icon = load_icon(config.get(), "schema/full_icon", NULL);
    style.current_half_icon = load_icon(config.get(), "schema/half_icon", NULL);
  }
  // load schema icon end
  config.reset();
}

void RimeWithWeaselHandler::_LoadAppInlinePreeditSet(WeaselSessionId ipc_id,
                                                     bool ignore_app_name) {
  SessionStatus& session_status = get_session_status(ipc_id);
  RimeSessionId session_id = session_status.session_id;
  static char _app_name[50];
  weasel_engine_get_property(m_engine.get(), session_id, "client_app",
                             _app_name, sizeof(_app_name) - 1);
  std::string app_name(_app_name);
  if (!ignore_app_name && m_last_app_name == app_name)
    return;
  m_last_app_name = app_name;
  bool inline_preedit = session_status.style.inline_preedit;
  bool found = false;
  if (!app_name.empty()) {
    auto it = m_app_options.find(app_name);
    if (it != m_app_options.end()) {
      AppOptions& options(m_app_options[it->first]);
      for (const auto& pair : options) {
        if (pair.first == "inline_preedit") {
          weasel_engine_set_option(m_engine.get(), session_id,
                                   pair.first.c_str(), Bool(pair.second));
          session_status.style.inline_preedit = Bool(pair.second);
          found = true;
          break;
        }
      }
    }
  }
  if (!found) {
    session_status.style.inline_preedit = m_base_style.inline_preedit;
    // load from schema.
    engine::WithStatus(
        m_engine.get(), session_id, [&](const WeaselStatusView& status) {
          std::string schema_id = status.schema_id ? status.schema_id : "";
          auto config = engine::OpenSchema(m_engine.get(), schema_id.c_str());
          if (config) {
            Bool value = False;
            if (weasel_engine_config_bool(config.get(), "style/inline_preedit",
                                          &value)) {
              session_status.style.inline_preedit = value;
            }
            config.reset();
          }
        });
  }
  if (session_status.style.inline_preedit != inline_preedit)
    _UpdateInlinePreeditStatus(ipc_id);
}

bool RimeWithWeaselHandler::_ShowMessage(Context& ctx, Status& status) {
  std::lock_guard<std::mutex> lock(m_notifier_mutex);
  if (m_message_type.empty() || m_message_value.empty())
    return m_ui->IsCountingDown();
  // show as auxiliary string
  std::wstring& tips(ctx.aux.str);
  bool show_icon = false;
  if (m_message_type == "deploy") {
    if (m_message_value == "start")
      tips = m_deploy_start;
    else if (m_message_value == "success")
      tips = m_deploy_success;
    else if (m_message_value == "failure")
      tips = m_deploy_failure;
  } else if (m_message_type == "schema") {
    tips = /*L"【" + */ status.schema_name /* + L"】"*/;
  } else if (m_message_type == "option") {
    status.type = SCHEMA;
    if (m_message_value == "!ascii_mode") {
      show_icon = true;
    } else if (m_message_value == "ascii_mode") {
      show_icon = true;
    } else
      tips = u8tow(m_message_label);

    if (m_message_value == "full_shape" || m_message_value == "!full_shape")
      status.type = FULL_SHAPE;
  }
  auto counter = m_ui->IsCountingDown();
  if (!show_icon && counter)
    return counter;
  auto foption = m_show_notifications.find(m_option_name);
  auto falways = m_show_notifications.find("always");
  if ((!add_session && (foption != m_show_notifications.end() ||
                        falways != m_show_notifications.end())) ||
      m_message_type == "deploy") {
    m_ui->Update(ctx, status);
    // For icon-only notifications, status/context may be unchanged and Update()
    // can early-return; force a refresh before showing timeout tip.
    m_ui->Refresh();
    if (m_show_notifications_time)
      m_ui->ShowWithTimeout(m_show_notifications_time);
    return true;
  } else {
    return m_ui->IsCountingDown();
  }
}
bool RimeWithWeaselHandler::_Respond(WeaselSessionId ipc_id, EatLine eat) {
  std::wstring body;
  body.reserve(4096);
  std::vector<const char*> actions;
  actions.reserve(8);

  SessionStatus& session_status = get_session_status(ipc_id);
  RimeSessionId session_id = session_status.session_id;
  engine::WithCommit(
      m_engine.get(), session_id, [&](const WeaselCommitView& commit) {
        actions.push_back("commit");
        std::wstring commit_text_w =
            escape_string(u8tow(commit.text ? commit.text : ""));
        body.append(L"commit=").append(commit_text_w).append(L"\n");
      });

  bool is_composing = false;
  static const std::wstring Bool_wstring[] = {L"0", L"1"};
  engine::WithStatus(
      m_engine.get(), session_id, [&](const WeaselStatusView& status) {
        is_composing = !!status.composing;
        actions.push_back("status");
        body.append(L"status.ascii_mode=")
            .append(Bool_wstring[!!status.ascii_mode])
            .append(L"\n")
            .append(L"status.composing=")
            .append(Bool_wstring[!!status.composing])
            .append(L"\n")
            .append(L"status.disabled=")
            .append(Bool_wstring[!!status.disabled])
            .append(L"\n")
            .append(L"status.full_shape=")
            .append(Bool_wstring[!!status.full_shape])
            .append(L"\n")
            .append(L"status.schema_id=")
            .append(status.schema_id ? u8tow(status.schema_id) : std::wstring())
            .append(L"\n");
        if (m_global_ascii_mode &&
            (session_status.ascii_mode != (status.ascii_mode != 0))) {
          for (auto& pair : m_session_status_map) {
            if (pair.first != ipc_id)
              weasel_engine_set_option(m_engine.get(),
                                       to_session_id(pair.first), "ascii_mode",
                                       !!status.ascii_mode);
          }
        }
        session_status.ascii_mode = !!status.ascii_mode;
      });

  engine::WithContext(
      m_engine.get(), session_id, [&](const WeaselContextView& ctx) {
        bool has_candidates = ctx.num_candidates > 0;
        CandidateInfo cinfo;
        if (has_candidates) {
          _GetCandidateInfo(cinfo, ctx);
        }
        if (is_composing) {
          const char* preedit = ctx.preedit ? ctx.preedit : "";
          const auto& start = ctx.sel_start;
          const auto& end = ctx.sel_end;
          const auto& cursor = ctx.cursor_pos;
          static const auto u8towstring = [](const char* u8str, int len = 0) {
            return std::to_wstring(utf8towcslen(u8str, len));
          };
          actions.push_back("ctx");
          switch (session_status.style.preedit_type) {
            case UIStyle::PREVIEW: {
              if (ctx.commit_preview) {
                const char* first_utf8 = ctx.commit_preview;
                const size_t first_len = std::strlen(first_utf8);
                const std::wstring first_w = escape_string(u8tow(first_utf8));
                const std::wstring tmp =
                    u8towstring(first_utf8, (int)first_len);
                body.append(L"ctx.preedit=")
                    .append(first_w)
                    .append(L"\n")
                    .append(L"ctx.preedit.cursor=")
                    .append(u8towstring(first_utf8, 0))
                    .append(L",")
                    .append(tmp)
                    .append(L",")
                    .append(tmp)
                    .append(L"\n");
                break;
              }
              // no preview, fall back to composition
            }
            case UIStyle::COMPOSITION: {
              body.append(L"ctx.preedit=")
                  .append(escape_string(u8tow(preedit)))
                  .append(L"\n");
              if (start <= end) {
                body.append(L"ctx.preedit.cursor=")
                    .append(u8towstring(preedit, start))
                    .append(L",")
                    .append(u8towstring(preedit, end))
                    .append(L",")
                    .append(u8towstring(preedit, cursor))
                    .append(L"\n");
              }
              break;
            }
            case UIStyle::PREVIEW_ALL: {
              body.append(L"ctx.preedit=")
                  .append(escape_string(u8tow(preedit)))
                  .append(L"  [");
              auto label_valid = session_status.style.label_font_point > 0;
              auto comment_valid = session_status.style.comment_font_point > 0;
              const std::wstring mark_text_w =
                  session_status.style.mark_text.empty()
                      ? std::wstring(L"*")
                      : session_status.style.mark_text;
              for (size_t i = 0; i < ctx.num_candidates; i++) {
                std::wstring label_w;
                if (label_valid) {
                  wchar_t buf_lbl[128];
                  swprintf_s<128>(
                      buf_lbl, session_status.style.label_text_format.c_str(),
                      cinfo.labels.at(i).str.c_str());
                  label_w = std::wstring(buf_lbl);
                }
                std::wstring comment_w =
                    comment_valid ? cinfo.comments.at(i).str : std::wstring();
                std::wstring prefix_w =
                    (i != static_cast<size_t>(ctx.highlighted)) ? std::wstring()
                                                                : mark_text_w;
                body.append(L" ")
                    .append(prefix_w)
                    .append(escape_string(label_w))
                    .append(cinfo.candies.at(i).str)
                    .append(L" ")
                    .append(escape_string(comment_w));
              }
              body.append(L" ]\n");
              if (start <= end) {
                body.append(L"ctx.preedit.cursor=")
                    .append(u8towstring(preedit, start))
                    .append(L",")
                    .append(u8towstring(preedit, end))
                    .append(L",")
                    .append(u8towstring(preedit, cursor))
                    .append(L"\n");
              }
              break;
            }
          }
        }
        if (has_candidates) {
          std::wstringstream ss;
          boost::archive::text_woarchive oa(ss);

          oa << cinfo;

          auto s = ss.str();
          body.append(L"ctx.cand=").append(std::move(s)).append(L"\n");
        }
      });

  // configuration information
  actions.push_back("config");
  body.append(L"config.inline_preedit=")
      .append(std::to_wstring((int)session_status.style.inline_preedit))
      .append(L"\n");
  body.append(L"config.reserve_mark_space=")
      .append(session_status.style.reserve_mark_space ? L"1\n" : L"0\n");

  // style
  if (!session_status.__synced) {
    std::wstringstream ss;
    boost::archive::text_woarchive oa(ss);
    oa << session_status.style;

    actions.push_back("style");
    body.append(L"style=").append(ss.str()).append(L"\n");
    session_status.__synced = true;
  }

  // summarize: send header first to avoid vector head-insert cost
  std::wstring header;
  if (actions.empty()) {
    header = L"action=noop\n";
  } else {
    std::string actionList;
    actionList.reserve(64);
    for (size_t i = 0; i < actions.size(); ++i) {
      if (i > 0)
        actionList += ',';
      actionList += actions[i];
    }
    header = std::wstring(L"action=") + u8tow(actionList) + L"\n";
  }
  if (!eat(header))
    return false;

  body.append(L".\n");
  if (!eat(body))
    return false;

  return true;
}

// Read paths through the Rust-owned configuration. Each iterator is released
// before any nested lookup is made by the callback.
static void ForEachRimeMap(
    const WeaselConfig* config,
    const std::string& path,
    const std::function<void(const char* key, const char* child_path)>& cb) {
  engine::ForEachEntry(config, path.c_str(), false, cb);
}

static void ForEachRimeList(
    const WeaselConfig* config,
    const std::string& path,
    const std::function<void(const char* item_path)>& cb) {
  engine::ForEachEntry(
      config, path.c_str(), true,
      [&](const char*, const char* item_path) { cb(item_path); });
}

void RimeWithWeaselHandler::_UpdateShowNotifications(const WeaselConfig* config,
                                                     bool initialize) {
  Bool show_notifications = true;
  if (initialize)
    m_show_notifications_base.clear();
  m_show_notifications.clear();

  if (weasel_engine_config_bool(config, "show_notifications",
                                &show_notifications)) {
    // config read as bool, for global all on or off
    if (show_notifications)
      m_show_notifications["always"] = true;
    if (initialize)
      m_show_notifications_base = m_show_notifications;
  } else {
    // read as list using helper
    ForEachRimeList(config, "show_notifications", [&](const char* item_path) {
      char buffer[256] = {0};
      if (weasel_engine_config_string(config, item_path, buffer, 256))
        m_show_notifications[std::string(buffer)] = true;
    });
    if (initialize)
      m_show_notifications_base = m_show_notifications;
    if (m_show_notifications.empty()) {
      // not configured, or incorrect type
      if (initialize)
        m_show_notifications_base["always"] = true;
      m_show_notifications = m_show_notifications_base;
    }
  }
}

bool LoadWeaselUIStyleColors(RimeConfig* config,
                             UIStyle& style,
                             const std::string& theme);

static bool _UpdateUIStyleColor(const WeaselConfig* config,
                                UIStyle& style,
                                const std::string& color) {
  return LoadWeaselUIStyleColors(weasel_engine_config_raw(config), style,
                                 color);
}

static void _UpdateUIStyle(const WeaselConfig* config,
                           UI* ui,
                           bool initialize) {
  LoadWeaselUIStyle(weasel_engine_config_raw(config), ui->style(), initialize);
}

static void _LoadAppOptions(const WeaselConfig* config,
                            AppOptionsByAppName& app_options) {
  app_options.clear();
  ForEachRimeMap(
      config, "app_options", [&](const char* app_key, const char* app_path) {
        AppOptions& options(app_options[app_key]);
        ForEachRimeMap(
            config, app_path, [&](const char* opt_key, const char* opt_path) {
              Bool value = False;
              if (weasel_engine_config_bool(config, opt_path, &value)) {
                options[opt_key] = !!value;
              }
            });
      });
}

void RimeWithWeaselHandler::_GetStatus(Status& stat,
                                       WeaselSessionId ipc_id,
                                       Context& ctx) {
  SessionStatus& session_status = get_session_status(ipc_id);
  RimeSessionId session_id = session_status.session_id;
  engine::WithStatus(
      m_engine.get(), session_id, [&](const WeaselStatusView& status) {
        std::string schema_id = "";
        if (status.schema_id)
          schema_id = status.schema_id;
        stat.schema_name = u8tow(status.schema_name ? status.schema_name : "");
        stat.schema_id = u8tow(status.schema_id ? status.schema_id : "");
        stat.ascii_mode = !!status.ascii_mode;
        stat.composing = !!status.composing;
        stat.disabled = !!status.disabled;
        stat.full_shape = !!status.full_shape;
        if (schema_id != m_last_schema_id) {
          session_status.__synced = false;
          m_last_schema_id = schema_id;
          if (schema_id != ".default") {  // don't load for schema select menu
            bool inline_preedit = session_status.style.inline_preedit;
            _LoadSchemaSpecificSettings(ipc_id, schema_id);
            _LoadAppInlinePreeditSet(ipc_id, true);
            if (session_status.style.inline_preedit != inline_preedit)
              // in case of inline_preedit set in schema
              _UpdateInlinePreeditStatus(ipc_id);
            // refresh icon after schema changed
            _RefreshTrayIcon(m_engine.get(), session_id, _UpdateUICallback);
            m_ui->style() = session_status.style;
            if (m_show_notifications.find("schema") !=
                    m_show_notifications.end() &&
                m_show_notifications_time > 0) {
              ctx.aux.str = stat.schema_name;
              m_ui->Update(ctx, stat);
              m_ui->ShowWithTimeout(m_show_notifications_time);
            }
          }
        }
      });
}

void RimeWithWeaselHandler::_GetContext(Context& weasel_context,
                                        RimeSessionId session_id) {
  engine::WithContext(
      m_engine.get(), session_id, [&](const WeaselContextView& ctx) {
        if (ctx.length > 0) {
          weasel_context.preedit.str = u8tow(ctx.preedit ? ctx.preedit : "");
          if (ctx.sel_start < ctx.sel_end) {
            TextAttribute attr;
            attr.type = HIGHLIGHTED;
            attr.range.start =
                utf8towcslen(ctx.preedit ? ctx.preedit : "", ctx.sel_start);
            attr.range.end =
                utf8towcslen(ctx.preedit ? ctx.preedit : "", ctx.sel_end);

            weasel_context.preedit.attributes.push_back(attr);
          }
        }
        if (ctx.num_candidates) {
          CandidateInfo& cinfo(weasel_context.cinfo);
          _GetCandidateInfo(cinfo, ctx);
        }
      });
}

void RimeWithWeaselHandler::_UpdateInlinePreeditStatus(WeaselSessionId ipc_id) {
  if (!m_ui)
    return;
  SessionStatus& session_status = get_session_status(ipc_id);
  RimeSessionId session_id = session_status.session_id;
  // set inline_preedit option
  bool inline_preedit = session_status.style.inline_preedit;
  weasel_engine_set_option(m_engine.get(), session_id, "inline_preedit",
                           Bool(inline_preedit));
  // show soft cursor on weasel panel but not inline
  weasel_engine_set_option(m_engine.get(), session_id, "soft_cursor",
                           Bool(!inline_preedit));
}
