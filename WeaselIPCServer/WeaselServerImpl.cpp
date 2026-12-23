#include <tchar.h>
#include "WeaselServerImpl.h"
#include <WeaselMessageLoop.h>
#include <Windows.h>
#include <resource.h>

import std;
import weasel.process;
import weasel.log;
import weasel.system;
import weasel.system_theme;

using namespace weasel;

static std::mutex g_api_mutex;
static constexpr UINT_PTR kColorRefreshTimer = 1;
static constexpr UINT_PTR kTrayRefreshTimer = 2;

struct ServerImpl::theme_observer {
  theme_observer(HWND window, UINT message) : value(window, message) {}
  system_theme::observer value;
};

ServerImpl::ServerImpl()
    : channel(std::make_unique<PipeServer>(GetPipeName(), sa.get_attr())),
      m_pRequestHandler(NULL),
      m_darkMode(weasel::is_user_dark_mode()) {
  m_hUser32Module = GetModuleHandle(_T("user32.dll"));
}

ServerImpl::~ServerImpl() {
  _Finailize();
}

void ServerImpl::_StopPipeThread() {
  if (!pipeThread.joinable())
    return;
  pipeThread.request_stop();
  // Workers can be inside a synchronous window call on this thread. Service
  // sent messages while waiting, without dispatching new posted commands.
  const HANDLE thread = pipeThread.native_handle();
  while (::MsgWaitForMultipleObjectsEx(1, &thread, INFINITE, QS_SENDMESSAGE,
                                       MWMO_INPUTAVAILABLE) ==
         WAIT_OBJECT_0 + 1) {
    MSG message{};
    ::PeekMessageW(&message, nullptr, 0, 0, PM_NOREMOVE | PM_QS_SENDMESSAGE);
  }
  pipeThread.join();
}

void ServerImpl::_Finailize() {
  _StopPipeThread();
  if (m_hWnd && ::IsWindow(m_hWnd))
    ::DestroyWindow(m_hWnd);
}

LRESULT ServerImpl::OnColorChange(UINT uMsg,
                                  WPARAM wParam,
                                  LPARAM lParam,
                                  BOOL& bHandled) {
  if (uMsg == WM_TIMER && wParam == kTrayRefreshTimer) {
    ::KillTimer(m_hWnd, kTrayRefreshTimer);
    if (m_trayRefreshCallback)
      m_trayRefreshCallback();
    return 0;
  }
  if (uMsg == WM_TIMER && wParam != kColorRefreshTimer) {
    bHandled = FALSE;
    return 0;
  }
  // A pipe worker may be waiting for a window operation on this thread.
  // Retry via a timer rather than block the message loop on its mutex.
  std::unique_lock<std::mutex> guard(g_api_mutex, std::try_to_lock);
  if (!guard.owns_lock()) {
    ::SetTimer(m_hWnd, kColorRefreshTimer, 30, nullptr);
    return 0;
  }
  ::KillTimer(m_hWnd, kColorRefreshTimer);
  const bool palette_changed =
      m_system_colors && m_system_colors->value.refresh();
  const BOOL dark_mode = weasel::is_user_dark_mode();
  if (m_pRequestHandler && (dark_mode != m_darkMode || palette_changed)) {
    m_darkMode = dark_mode;
    m_pRequestHandler->UpdateColorTheme(m_darkMode);
  }
  return 0;
}

LRESULT ServerImpl::OnCreate(UINT uMsg,
                             WPARAM wParam,
                             LPARAM lParam,
                             BOOL& bHandled) {
  // The title is set at creation, including for the isolated test window.
  m_system_colors =
      std::make_unique<theme_observer>(m_hWnd, WM_WEASEL_SERVICE_NOTIFY + 1);
  return 0;
}

LRESULT ServerImpl::OnClose(UINT uMsg,
                            WPARAM wParam,
                            LPARAM lParam,
                            BOOL& bHandled) {
  Stop();
  return 0;
}

LRESULT ServerImpl::OnDestroy(UINT uMsg,
                              WPARAM wParam,
                              LPARAM lParam,
                              BOOL& bHandled) {
  ::KillTimer(m_hWnd, kColorRefreshTimer);
  ::KillTimer(m_hWnd, kTrayRefreshTimer);
  m_system_colors.reset();
  bHandled = FALSE;
  return 1;
}

LRESULT ServerImpl::OnQueryEndSystemSession(UINT uMsg,
                                            WPARAM wParam,
                                            LPARAM lParam,
                                            BOOL& bHandled) {
  return TRUE;
}

LRESULT ServerImpl::OnEndSystemSession(UINT uMsg,
                                       WPARAM wParam,
                                       LPARAM lParam,
                                       BOOL& bHandled) {
  if (!wParam)
    return 0;
  _StopPipeThread();
  if (m_pRequestHandler) {
    m_pRequestHandler->Finalize();
    m_pRequestHandler = nullptr;
  }
  return 0;
}

LRESULT ServerImpl::OnCommand(UINT uMsg,
                              WPARAM wParam,
                              LPARAM lParam,
                              BOOL& bHandled) {
  UINT uID = LOWORD(wParam);
  switch (uID) {
    case ID_WEASELTRAY_ENABLE_ASCII:
      m_pRequestHandler->SetOption(lParam, "ascii_mode", true);
      return 0;
    case ID_WEASELTRAY_DISABLE_ASCII:
      m_pRequestHandler->SetOption(lParam, "ascii_mode", false);
      return 0;
    default:;
  }

  std::map<UINT, CommandHandler>::iterator it = m_MenuHandlers.find(uID);
  if (it == m_MenuHandlers.end()) {
    bHandled = FALSE;
    return 0;
  }
  it->second();  // execute command
  return 0;
}

LRESULT ServerImpl::OnServiceNotifyMessage(UINT uMsg,
                                           WPARAM wParam,
                                           LPARAM lParam,
                                           BOOL& bHandled) {
  // Runs on the server message thread, NOT on a pipe worker thread and
  // without holding g_api_mutex, so that Shell_NotifyIcon inside the tray
  // update can never deadlock against the taskbar UI thread.
  if (wParam) {
    // The Explorer workaround delays applying the newest captured snapshot.
    ::SetTimer(m_hWnd, kTrayRefreshTimer, 100, nullptr);
  } else {
    ::KillTimer(m_hWnd, kTrayRefreshTimer);
    if (m_trayRefreshCallback)
      m_trayRefreshCallback();
  }
  return 0;
}

DWORD ServerImpl::OnCommand(WEASEL_IPC_COMMAND uMsg,
                            DWORD wParam,
                            DWORD lParam) {
  BOOL handled = TRUE;
  OnCommand(uMsg, wParam, lParam, handled);
  return handled;
}

HWND ServerImpl::Start() {
  std::wstring instanceName = L"(WEASEL)Furandōru-Sukāretto-";
  instanceName += weasel::get_username();
  HANDLE mutex = ::CreateMutexW(nullptr, FALSE, instanceName.c_str());
  const DWORD error = ::GetLastError();
  instanceMutex.reset(mutex);
  const bool areYouOK = !instanceMutex || error == ERROR_ALREADY_EXISTS;

  if (areYouOK) {
    instanceMutex.reset();
    weasel::log(weasel::log_level::error)
        << "unable to acquire WeaselServer instance mutex: " << error;
    return 0;  // assure single instance
  }

  HWND hwnd = CreateMessageWindow(WEASEL_IPC_WINDOW);
  if (!hwnd)
    weasel::log(weasel::log_level::error)
        << "ServerImpl::Create failed, error: " << GetLastError();

  return hwnd;
}

int ServerImpl::Stop() {
  // DO NOT exit process or finalize here
  // Let WeaselServer handle this
  ::PostMessageW(m_hWnd, WM_QUIT, 0, 0);
  return 0;
}

int ServerImpl::Run() {
  pipeThread = std::jthread([this](std::stop_token stop) {
    try {
      channel->Listen(
          stop, [this, stop](PipeMessage msg, PipeConnection& connection) {
            DWORD result;
            {
              std::lock_guard guard(g_api_mutex);
              if (stop.stop_requested())
                return;
              result = HandlePipeMessage(msg, connection);
            }
            // Finish the reply before posting shutdown, even if the peer
            // vanished.
            auto shutdown = wil::scope_exit([&] {
              if (msg.Msg == WEASEL_IPC_SHUTDOWN_SERVER)
                Stop();
            });
            connection.Send(result);
          });
    } catch (...) {
      weasel::log(weasel::log_level::error) << "IPC listener failed";
      Stop();
    }
  });

  auto cleanup = wil::scope_exit([this] { _StopPipeThread(); });
  return RunMessageLoop();
}

DWORD ServerImpl::OnEcho(WEASEL_IPC_COMMAND uMsg, DWORD wParam, DWORD lParam) {
  if (!m_pRequestHandler)
    return 0;
  return m_pRequestHandler->FindSession(lParam);
}

DWORD ServerImpl::OnStartSession(WEASEL_IPC_COMMAND uMsg,
                                 DWORD wParam,
                                 DWORD lParam,
                                 PipeConnection& connection) {
  if (!m_pRequestHandler)
    return 0;
  return m_pRequestHandler->AddSession(
      reinterpret_cast<LPWSTR>(connection.ReceiveBuffer()),
      [&connection](std::wstring& msg) -> bool {
        connection << msg;
        return true;
      });
}

DWORD ServerImpl::OnEndSession(WEASEL_IPC_COMMAND uMsg,
                               DWORD wParam,
                               DWORD lParam) {
  if (!m_pRequestHandler)
    return 0;
  return m_pRequestHandler->RemoveSession(lParam);
}

DWORD ServerImpl::OnKeyEvent(WEASEL_IPC_COMMAND uMsg,
                             DWORD wParam,
                             DWORD lParam,
                             PipeConnection& connection) {
  if (!m_pRequestHandler /* || !m_pSharedMemory*/)
    return 0;

  auto eat = [&connection](std::wstring& msg) -> bool {
    connection << msg;
    return true;
  };
  return m_pRequestHandler->ProcessKeyEvent(KeyEvent(wParam), lParam, eat);
}

DWORD ServerImpl::OnShutdownServer(WEASEL_IPC_COMMAND uMsg,
                                   DWORD wParam,
                                   DWORD lParam) {
  // HandlePipeMessage posts shutdown after the reply is written.
  return 0;
}

DWORD ServerImpl::OnFocusIn(WEASEL_IPC_COMMAND uMsg,
                            DWORD wParam,
                            DWORD lParam) {
  if (!m_pRequestHandler)
    return 0;
  m_pRequestHandler->FocusIn(wParam, lParam);
  return 0;
}

DWORD ServerImpl::OnFocusOut(WEASEL_IPC_COMMAND uMsg,
                             DWORD wParam,
                             DWORD lParam) {
  if (!m_pRequestHandler)
    return 0;
  m_pRequestHandler->FocusOut(wParam, lParam);
  return 0;
}

DWORD ServerImpl::OnUpdateInputPosition(WEASEL_IPC_COMMAND uMsg,
                                        DWORD wParam,
                                        DWORD lParam) {
  if (!m_pRequestHandler)
    return 0;
  /*
   * 移位标志 = 1bit == 0
   * height: 0~127 = 7bit
   * top:-2048~2047 = 12bit（有符号）
   * left:-2048~2047 = 12bit（有符号）
   *
   * 高解析度下：
   * 移位标志 = 1bit == 1
   * height: 0~254 = 7bit（舍弃低1位）
   * top: -4096~4094 = 12bit（有符号，舍弃低1位）
   * left: -4096~4094 = 12bit（有符号，舍弃低1位）
   */
  RECT rc;
  int hi_res = (wParam >> 31) & 0x01;
  rc.left = ((wParam & 0x7ff) - (wParam & 0x800)) << hi_res;
  rc.top = (((wParam >> 12) & 0x7ff) - ((wParam >> 12) & 0x800)) << hi_res;
  const int width = 6;
  int height = ((wParam >> 24) & 0x7f) << hi_res;
  rc.right = rc.left + width;
  rc.bottom = rc.top + height;

  {
    using PPTLPFPMDPI = BOOL(WINAPI*)(HWND, LPPOINT);
    PPTLPFPMDPI PhysicalToLogicalPointForPerMonitorDPI =
        (PPTLPFPMDPI)::GetProcAddress(m_hUser32Module,
                                      "PhysicalToLogicalPointForPerMonitorDPI");
    POINT lt = {rc.left, rc.top};
    POINT rb = {rc.right, rc.bottom};
    PhysicalToLogicalPointForPerMonitorDPI(NULL, &lt);
    PhysicalToLogicalPointForPerMonitorDPI(NULL, &rb);
    rc = {lt.x, lt.y, rb.x, rb.y};
  }

  m_pRequestHandler->UpdateInputPosition(rc, lParam);
  return 0;
}

DWORD ServerImpl::OnStartMaintenance(WEASEL_IPC_COMMAND uMsg,
                                     DWORD wParam,
                                     DWORD lParam) {
  if (m_pRequestHandler)
    m_pRequestHandler->StartMaintenance();
  return 0;
}

DWORD ServerImpl::OnEndMaintenance(WEASEL_IPC_COMMAND uMsg,
                                   DWORD wParam,
                                   DWORD lParam) {
  if (m_pRequestHandler)
    m_pRequestHandler->EndMaintenance();
  return 0;
}

DWORD ServerImpl::OnCommitComposition(WEASEL_IPC_COMMAND uMsg,
                                      DWORD wParam,
                                      DWORD lParam) {
  if (m_pRequestHandler)
    m_pRequestHandler->CommitComposition(lParam);
  return 0;
}

DWORD ServerImpl::OnClearComposition(WEASEL_IPC_COMMAND uMsg,
                                     DWORD wParam,
                                     DWORD lParam) {
  if (m_pRequestHandler)
    m_pRequestHandler->ClearComposition(lParam);
  return 0;
}

DWORD ServerImpl::OnSelectCandidateOnCurrentPage(WEASEL_IPC_COMMAND uMsg,
                                                 DWORD wParam,
                                                 DWORD lParam) {
  if (m_pRequestHandler)
    m_pRequestHandler->SelectCandidateOnCurrentPage(wParam, lParam);
  return 0;
}

DWORD ServerImpl::OnHighlightCandidateOnCurrentPage(
    WEASEL_IPC_COMMAND uMsg,
    DWORD wParam,
    DWORD lParam,
    PipeConnection& connection) {
  if (m_pRequestHandler) {
    auto eat = [&connection](std::wstring& msg) -> bool {
      connection << msg;
      return true;
    };
    m_pRequestHandler->HighlightCandidateOnCurrentPage(wParam, lParam, eat);
  }
  return 0;
}

DWORD ServerImpl::OnChangePage(WEASEL_IPC_COMMAND uMsg,
                               DWORD wParam,
                               DWORD lParam,
                               PipeConnection& connection) {
  if (m_pRequestHandler) {
    auto eat = [&connection](std::wstring& msg) -> bool {
      connection << msg;
      return true;
    };
    m_pRequestHandler->ChangePage(wParam, lParam, eat);
  }
  return 0;
}

DWORD ServerImpl::HandlePipeMessage(PipeMessage msg,
                                    PipeConnection& connection) {
  DWORD result = 0;
  switch (msg.Msg) {
    case WEASEL_IPC_ECHO:
      result = OnEcho(msg.Msg, msg.wParam, msg.lParam);
      break;
    case WEASEL_IPC_START_SESSION:
      result = OnStartSession(msg.Msg, msg.wParam, msg.lParam, connection);
      break;
    case WEASEL_IPC_END_SESSION:
      result = OnEndSession(msg.Msg, msg.wParam, msg.lParam);
      break;
    case WEASEL_IPC_PROCESS_KEY_EVENT:
      result = OnKeyEvent(msg.Msg, msg.wParam, msg.lParam, connection);
      break;
    case WEASEL_IPC_SHUTDOWN_SERVER:
      result = OnShutdownServer(msg.Msg, msg.wParam, msg.lParam);
      break;
    case WEASEL_IPC_FOCUS_IN:
      result = OnFocusIn(msg.Msg, msg.wParam, msg.lParam);
      break;
    case WEASEL_IPC_FOCUS_OUT:
      result = OnFocusOut(msg.Msg, msg.wParam, msg.lParam);
      break;
    case WEASEL_IPC_UPDATE_INPUT_POS:
      result = OnUpdateInputPosition(msg.Msg, msg.wParam, msg.lParam);
      break;
    case WEASEL_IPC_START_MAINTENANCE:
      result = OnStartMaintenance(msg.Msg, msg.wParam, msg.lParam);
      break;
    case WEASEL_IPC_END_MAINTENANCE:
      result = OnEndMaintenance(msg.Msg, msg.wParam, msg.lParam);
      break;
    case WEASEL_IPC_COMMIT_COMPOSITION:
      result = OnCommitComposition(msg.Msg, msg.wParam, msg.lParam);
      break;
    case WEASEL_IPC_CLEAR_COMPOSITION:
      result = OnClearComposition(msg.Msg, msg.wParam, msg.lParam);
      break;
    case WEASEL_IPC_SELECT_CANDIDATE_ON_CURRENT_PAGE:
      result = OnSelectCandidateOnCurrentPage(msg.Msg, msg.wParam, msg.lParam);
      break;
    case WEASEL_IPC_HIGHLIGHT_CANDIDATE_ON_CURRENT_PAGE:
      result = OnHighlightCandidateOnCurrentPage(msg.Msg, msg.wParam,
                                                 msg.lParam, connection);
      break;
    case WEASEL_IPC_CHANGE_PAGE:
      result = OnChangePage(msg.Msg, msg.wParam, msg.lParam, connection);
      break;
    case WEASEL_IPC_TRAY_COMMAND:
      result = OnCommand(msg.Msg, msg.wParam, msg.lParam);
      break;
    default:
      break;
  }
  return result;
}

// weasel::Server

Server::Server() : m_pImpl(new ServerImpl) {}

Server::~Server() {
  if (m_pImpl)
    delete m_pImpl;
}

HWND Server::Start() {
  return m_pImpl->Start();
}

int Server::Stop() {
  return m_pImpl->Stop();
}

int Server::Run() {
  return m_pImpl->Run();
}

void Server::SetRequestHandler(RequestHandler* pHandler) {
  m_pImpl->SetRequestHandler(pHandler);
}

void Server::AddMenuHandler(UINT uID, CommandHandler handler) {
  m_pImpl->AddMenuHandler(uID, handler);
}

void Server::SetTrayRefreshCallback(std::function<void()> callback) {
  m_pImpl->SetTrayRefreshCallback(callback);
}

HWND Server::GetHWnd() {
  return m_pImpl->GetHWnd();
}
