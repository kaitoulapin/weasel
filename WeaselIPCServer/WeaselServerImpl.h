#pragma once
#include <WeaselIPC.h>
#include <WeaselSystemTheme.h>
#include <map>
#include <Winnt.h>   // for security attributes constants
#include <aclapi.h>  // for ACL
#include <thread>
#include <WeaselPipeServer.h>

#include "SecurityAttribute.h"

namespace weasel {
class PipeServer;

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
  DWORD OnCommand(WEASEL_IPC_COMMAND uMsg, DWORD wParam, DWORD lParam);
  DWORD OnEcho(WEASEL_IPC_COMMAND uMsg, DWORD wParam, DWORD lParam);
  DWORD OnStartSession(WEASEL_IPC_COMMAND uMsg,
                       DWORD wParam,
                       DWORD lParam,
                       PipeConnection& connection);
  DWORD OnEndSession(WEASEL_IPC_COMMAND uMsg, DWORD wParam, DWORD lParam);
  DWORD OnKeyEvent(WEASEL_IPC_COMMAND uMsg,
                   DWORD wParam,
                   DWORD lParam,
                   PipeConnection& connection);
  DWORD OnShutdownServer(WEASEL_IPC_COMMAND uMsg, DWORD wParam, DWORD lParam);
  DWORD OnFocusIn(WEASEL_IPC_COMMAND uMsg, DWORD wParam, DWORD lParam);
  DWORD OnFocusOut(WEASEL_IPC_COMMAND uMsg, DWORD wParam, DWORD lParam);
  DWORD OnUpdateInputPosition(WEASEL_IPC_COMMAND uMsg,
                              DWORD wParam,
                              DWORD lParam);
  DWORD OnStartMaintenance(WEASEL_IPC_COMMAND uMsg, DWORD wParam, DWORD lParam);
  DWORD OnEndMaintenance(WEASEL_IPC_COMMAND uMsg, DWORD wParam, DWORD lParam);
  DWORD OnCommitComposition(WEASEL_IPC_COMMAND uMsg,
                            DWORD wParam,
                            DWORD lParam);
  DWORD OnClearComposition(WEASEL_IPC_COMMAND uMsg, DWORD wParam, DWORD lParam);
  DWORD OnSelectCandidateOnCurrentPage(WEASEL_IPC_COMMAND uMsg,
                                       DWORD wParam,
                                       DWORD lParam);
  DWORD OnHighlightCandidateOnCurrentPage(WEASEL_IPC_COMMAND uMsg,
                                          DWORD wParam,
                                          DWORD lParam,
                                          PipeConnection& connection);
  DWORD OnChangePage(WEASEL_IPC_COMMAND uMsg,
                     DWORD wParam,
                     DWORD lParam,
                     PipeConnection& connection);

 public:
  ServerImpl();
  ~ServerImpl();

  HWND Start();
  // The private server implementation can use a distinct class for isolated
  // tests.
  HWND CreateMessageWindow(const wchar_t* class_name);
  HWND GetHWnd() const noexcept { return m_hWnd; }
  int Stop();
  int Run();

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
  void _Finailize();
  void _StopPipeThread();
  DWORD HandlePipeMessage(PipeMessage msg, PipeConnection& connection);

  HWND m_hWnd = nullptr;
  SecurityAttribute sa;
  wil::unique_handle instanceMutex;
  std::unique_ptr<PipeServer> channel;
  std::jthread pipeThread;
  RequestHandler* m_pRequestHandler;  // reference
  std::map<UINT, CommandHandler> m_MenuHandlers;
  std::function<void()> m_trayRefreshCallback;
  HMODULE m_hUser32Module;
  BOOL m_darkMode;
  std::unique_ptr<system_theme::Observer> m_system_colors;
};

}  // namespace weasel
