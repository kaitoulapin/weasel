#pragma once

// Historical C++ server adapter used solely by native IPC tests.
#include <cstdint>
#include <functional>
#include <memory>
#include <string>
#include "../legacy_protocol.h"
#include <weasel_engine_binding.h>

#define WEASEL_IPC_WINDOW L"WeaselIPCWindow_1.0"
// Posted by the Rust tray mailbox to the server window so that Shell_NotifyIcon
// runs on the server message thread instead of a pipe worker thread.
#define WM_WEASEL_SERVICE_NOTIFY (WEASEL_IPC_LAST_COMMAND + 200)

namespace weasel {
// 處理請求之物件
struct RequestHandler {
  using EatLine = std::function<bool(std::wstring&)>;
  RequestHandler() {}
  virtual ~RequestHandler() {}
  virtual void Initialize() {}
  virtual void Finalize() {}
  virtual void apply_engine_effects(DWORD, std::uint32_t, EatLine) {}
  virtual void hide_candidates() {}
  virtual void move_candidates(const RECT&) {}
  virtual bool prepare_session_style(DWORD) { return false; }
  virtual void finish_session_style(DWORD, EatLine) {}
  virtual void clear_session_styles() {}
  virtual weasel_service_environment service_environment() { return {}; }
  virtual void apply_base_layer(const WeaselConfig*,
                                WeaselStyleLayer,
                                const char*) {}
  virtual void warmup_base_style() {}
  virtual bool reload_render_preferences(DWORD) { return false; }
  virtual void set_ascii_mode(DWORD session_id, bool enabled) {}
  virtual void UpdateColorTheme(BOOL darkMode) {}
};

// 事件處理函數
typedef std::function<bool()> CommandHandler;

class Server {
 public:
  Server();
  Server(const Server&) = delete;
  Server& operator=(const Server&) = delete;
  Server(Server&&) = delete;
  Server& operator=(Server&&) = delete;
  virtual ~Server();

  // 初始化服务
  HWND Start();
  // 结束服务
  int Stop();
  // 消息循环
  int Run(const std::function<int()>& message_loop);

  weasel_engine_view prepare_engine(const WeaselRuntimeTraits& traits);
  void SetRequestHandler(RequestHandler* pHandler);
  void AddMenuHandler(UINT uID, CommandHandler handler);
  void ClearMenuHandlers();
  HWND GetHWnd();

  // Callback invoked on the server message thread when a tray icon refresh is
  // requested from a pipe worker thread.
  void SetTrayRefreshCallback(std::function<void()> callback);

 private:
  struct implementation;
  std::unique_ptr<implementation> impl_;
};

}  // namespace weasel
