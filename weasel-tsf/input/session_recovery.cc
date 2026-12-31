module;
#include <windows.h>
#include <msctf.h>
#include <wil/com.h>
#include <ipc/model.h>
#include <wil/resource.h>
#include <tlhelp32.h>
#include "../diagnostics/composition_trace.h"

module weasel.tsf;
import weasel.tsf.ipc_client;
import :service;
import :candidate;

import weasel.tsf.response_parser;

import std;
import weasel.process;

void WeaselTSF::_Reconnect() {
  // Connect may resume the logical identity after a read-only timeout.
  // Disconnect is explicit teardown and must not be used on recovery.
  TSF_DIAGNOSTIC(const auto reconnect_start = ::GetTickCount64();)
  if (!m_client.Connect()) {
    TSF_TRACE("IpcReconnect", TSF_OBJECT(this),
              TSF_VALUE(::GetTickCount64() - reconnect_start, "elapsed_ms"),
              TSF_VALUE(m_client.last_transport_error(), "error"),
              TSF_VALUE(false, "connected"));
    return;
  }
  m_client.StartSession();
  TSF_TRACE("IpcReconnect", TSF_OBJECT(this),
            TSF_VALUE(::GetTickCount64() - reconnect_start, "elapsed_ms"),
            TSF_VALUE(m_client.last_transport_error(), "error"),
            TSF_VALUE(m_client.has_session(), "connected"));
  weasel::ResponseParser parser(NULL, NULL, &_status, NULL, &_cand->style());
  bool ok = m_client.GetResponseData(std::ref(parser));
  if (ok) {
    _UpdateLanguageBar(_status);
  }
}

bool WeaselTSF::_EnsureServerConnected() {
  if (!IsActive() || reconnect_state_.waiting(::GetTickCount64()))
    return false;
  if (!m_client.Echo()) {
    _Reconnect();
    if (!IsActive())
      return false;
    if (reconnect_state_.attempt_requires_probe()) {
      const HANDLE rawMutex =
          CreateMutexW(nullptr, TRUE, L"WeaselDeployerExclusiveMutex");
      const auto mutexError = GetLastError();
      wil::unique_handle mutex(rawMutex);
      auto releaseMutex = wil::scope_exit([&] {
        if (mutex && mutexError != ERROR_ALREADY_EXISTS)
          ReleaseMutex(mutex.get());
      });
      const auto count_server_process = []() -> int {
        int count = 0;
        const HANDLE handle = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if (handle == INVALID_HANDLE_VALUE)
          return 0;
        wil::unique_handle snap(handle);
        PROCESSENTRY32 pe{};
        pe.dwSize = sizeof(pe);
        if (Process32First(snap.get(), &pe)) {
          do {
            if (_wcsicmp(pe.szExeFile, L"WeaselServer.exe") == 0)
              ++count;
          } while (Process32Next(snap.get(), &pe));
        }
        return count;
      };
      if (!m_client.Echo() && mutex && mutexError != ERROR_ALREADY_EXISTS &&
          !count_server_process()) {
        // launch_local_program does not wait for the child. Reconnect on the
        // next key/focus callback, not on a detached thread in another
        // apartment.
        weasel::launch_local_program(_GetRootDir(), L"WeaselServer.exe");
      }
      reconnect_state_.reset_attempts();
    }
    if (!m_client.Echo()) {
      reconnect_state_.defer(::GetTickCount64());
      return false;
    }
  }
  reconnect_state_.reset();
  return true;
}
