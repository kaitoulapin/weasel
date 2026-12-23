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

static constexpr UINT_PTR kColorRefreshTimer = 1;
static constexpr UINT_PTR kTrayRefreshTimer = 2;

struct ServerImpl::theme_observer {
  theme_observer(HWND window, UINT message) : value(window, message) {}
  system_theme::observer value;
};

ServerImpl::ServerImpl() : ServerImpl(GetPipeName()) {}

ServerImpl::ServerImpl(std::wstring pipe_name)
    : pipe_name_(std::move(pipe_name)),
      dispatcher_(weasel_server_dispatcher_create(),
                  weasel_server_dispatcher_free),
      m_pRequestHandler(nullptr),
      m_darkMode(weasel::is_user_dark_mode()) {
  if (!dispatcher_)
    throw std::bad_alloc();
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
  // The Rust gate must be tried, never waited on by the message loop.
  const int result = weasel_server_try_effect(
      dispatcher_.get(),
      [](void* context) noexcept -> int {
        try {
          auto& self = *static_cast<ServerImpl*>(context);
          ::KillTimer(self.m_hWnd, kColorRefreshTimer);
          const bool palette_changed =
              self.m_system_colors && self.m_system_colors->value.refresh();
          const BOOL dark_mode = weasel::is_user_dark_mode();
          if (self.m_pRequestHandler &&
              (dark_mode != self.m_darkMode || palette_changed)) {
            self.m_darkMode = dark_mode;
            self.m_pRequestHandler->UpdateColorTheme(self.m_darkMode);
          }
          return 1;
        } catch (...) {
          return 0;
        }
      },
      this);
  if (!result)
    ::SetTimer(m_hWnd, kColorRefreshTimer, 30, nullptr);
  else if (result < 0)
    weasel::log(weasel::log_level::error) << "Color theme update failed";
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
      if (m_pRequestHandler)
        m_pRequestHandler->SetOption(lParam, "ascii_mode", true);
      return 0;
    case ID_WEASELTRAY_DISABLE_ASCII:
      if (m_pRequestHandler)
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
  // without holding the dispatch gate, so that Shell_NotifyIcon inside the tray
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
      listen_requests(stop);
    } catch (...) {
      weasel::log(weasel::log_level::error) << "IPC listener failed";
      Stop();
    }
  });

  auto cleanup = wil::scope_exit([this] { _StopPipeThread(); });
  return RunMessageLoop();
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
