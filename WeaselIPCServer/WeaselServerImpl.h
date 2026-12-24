#pragma once
#include <WeaselIPC.h>
#include <map>
#include <optional>
#include <weasel_server_runtime.h>
#include <weasel_server_startup.h>
#include <wil/resource.h>

namespace weasel {
class ServerImpl {
 public:
  LRESULT OnColorChange(UINT uMsg,
                        WPARAM wParam,
                        LPARAM lParam,
                        BOOL& bHandled);
  LRESULT OnCreate(UINT uMsg, WPARAM wParam, LPARAM lParam, BOOL& bHandled);
  LRESULT OnClose(UINT uMsg, WPARAM wParam, LPARAM lParam, BOOL& bHandled);
  LRESULT OnDestroy(UINT uMsg, WPARAM wParam, LPARAM lParam, BOOL& bHandled);
  LRESULT OnQueryEndSystemSession(UINT uMsg,
                                  WPARAM wParam,
                                  LPARAM lParam,
                                  BOOL& bHandled);
  LRESULT OnEndSystemSession(UINT uMsg,
                             WPARAM wParam,
                             LPARAM lParam,
                             BOOL& bHandled);
  LRESULT OnCommand(UINT uMsg, WPARAM wParam, LPARAM lParam, BOOL& bHandled);
  LRESULT OnServiceNotifyMessage(UINT uMsg,
                                 WPARAM wParam,
                                 LPARAM lParam,
                                 BOOL& bHandled);

 public:
  ServerImpl();
  explicit ServerImpl(std::wstring pipe_name);
  ~ServerImpl();

  HWND Start();
  // The private server implementation can use a distinct class for isolated
  // tests.
  HWND CreateMessageWindow(const wchar_t* class_name);
  HWND GetHWnd() const noexcept { return m_hWnd; }
  int Stop();
  int Run();
  int run_with_callbacks(const weasel_server_callbacks&, void* context);
  weasel_engine_view prepare_engine(const WeaselRuntimeTraits& traits) {
    return weasel_server_prepare_engine(&*runtime_, &traits,
                                        GetCurrentProcessId());
  }

  void SetRequestHandler(RequestHandler* pHandler) {
    m_pRequestHandler = pHandler;
  }
  void AddMenuHandler(UINT uID, CommandHandler& handler) {
    m_MenuHandlers[uID] = handler;
  }
  void SetTrayRefreshCallback(std::function<void()> callback) {
    m_trayRefreshCallback = callback;
  }

 private:
  static LRESULT CALLBACK WindowProc(HWND hwnd,
                                     UINT message,
                                     WPARAM wParam,
                                     LPARAM lParam);
  LRESULT DispatchMessage(HWND hwnd,
                          UINT message,
                          WPARAM wParam,
                          LPARAM lParam);
  void finalize();
  void stop_listener() noexcept;

  HWND m_hWnd = nullptr;
  std::optional<rust::Box<ServerInstance>> instance_guard_;
  std::wstring pipe_name_;
  rust::Box<ServerRuntime> runtime_;
  RequestHandler* m_pRequestHandler;  // reference
  std::map<UINT, CommandHandler> m_MenuHandlers;
  std::function<void()> m_trayRefreshCallback;
  BOOL m_darkMode;
  struct theme_observer;
  std::unique_ptr<theme_observer> m_system_colors;
};

}  // namespace weasel
