#include <tchar.h>
#include "WeaselServerImpl.h"
#include <Windows.h>
#include <resource.h>

import std;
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
      runtime_(weasel_server_runtime_create(), weasel_server_runtime_free),
      m_pRequestHandler(nullptr),
      m_darkMode(weasel::is_user_dark_mode()) {
  if (!runtime_)
    throw std::bad_alloc();
}

ServerImpl::~ServerImpl() {
  finalize();
}

void ServerImpl::stop_listener() noexcept {
  if (const auto error = weasel_server_stop(runtime_.get())) {
    try {
      weasel::log(weasel::log_level::error)
          << "IPC listener join failed: " << error;
    } catch (...) {
      // Cleanup must never unwind.
    }
  }
}

void ServerImpl::finalize() {
  stop_listener();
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
      runtime_.get(),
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
  stop_listener();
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
  if (uID == ID_WEASELTRAY_ENABLE_ASCII || uID == ID_WEASELTRAY_DISABLE_ASCII) {
    // IPC commands already run under the Rust dispatch gate. A direct
    // WM_COMMAND on the window thread must not borrow engine state while
    // a pipe worker holds it, or block a worker making a sent window call.
    const bool ascii = uID == ID_WEASELTRAY_ENABLE_ASCII;
    if (uMsg == WEASEL_IPC_TRAY_COMMAND) {
      if (m_pRequestHandler)
        m_pRequestHandler->SetOption(lParam, "ascii_mode", ascii);
    } else {
      struct option_effect {
        RequestHandler* handler;
        DWORD session;
        bool value;
      } effect{m_pRequestHandler, static_cast<DWORD>(lParam), ascii};
      const int result = weasel_server_try_effect(
          runtime_.get(),
          [](void* context) noexcept -> int {
            try {
              const auto& option = *static_cast<const option_effect*>(context);
              if (option.handler)
                option.handler->SetOption(option.session, "ascii_mode",
                                          option.value);
              return 1;
            } catch (...) {
              return 0;
            }
          },
          &effect);
      if (result == 0)
        ::PostMessageW(m_hWnd, WM_COMMAND, wParam, lParam);
    }
    return 0;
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
  std::uint32_t error{};
  instance_guard_.reset(weasel_server_instance_acquire(&error));
  if (!instance_guard_) {
    weasel::log(weasel::log_level::error)
        << "unable to acquire WeaselServer instance mutex: " << error;
    return nullptr;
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

weasel_engine_view Server::prepare_engine(const WeaselRuntimeTraits& traits) {
  return m_pImpl->prepare_engine(traits);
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
