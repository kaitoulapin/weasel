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

void tsf_service::reconnect() {
  // Connect may resume the logical identity after a read-only timeout.
  // Disconnect is explicit teardown and must not be used on recovery.
  TSF_DIAGNOSTIC(const auto reconnect_start = ::GetTickCount64();)
  if (!client_.connect()) {
    TSF_TRACE("IpcReconnect", TSF_OBJECT(this),
              TSF_VALUE(::GetTickCount64() - reconnect_start, "elapsed_ms"),
              TSF_VALUE(client_.last_transport_error(), "error"),
              TSF_VALUE(false, "connected"));
    return;
  }
  client_.start_session();
  TSF_TRACE("IpcReconnect", TSF_OBJECT(this),
            TSF_VALUE(::GetTickCount64() - reconnect_start, "elapsed_ms"),
            TSF_VALUE(client_.last_transport_error(), "error"),
            TSF_VALUE(client_.has_session(), "connected"));
  weasel::response_parser parser(nullptr, nullptr, &status_, nullptr,
                                 &candidate_list_->style());
  bool ok = client_.get_response_data(std::ref(parser));
  if (ok) {
    update_language_bar(status_);
  }
}

bool tsf_service::ensure_server_connected() {
  if (!is_active() || reconnect_state_.waiting(::GetTickCount64()))
    return false;
  if (!client_.echo()) {
    reconnect();
    if (!is_active())
      return false;
    if (reconnect_state_.attempt_requires_probe()) {
      const HANDLE raw_mutex =
          CreateMutexW(nullptr, TRUE, L"WeaselDeployerExclusiveMutex");
      const auto mutex_error = GetLastError();
      wil::unique_handle mutex(raw_mutex);
      auto release_mutex = wil::scope_exit([&] {
        if (mutex && mutex_error != ERROR_ALREADY_EXISTS)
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
        for (auto next = Process32First(snap.get(), &pe); next;
             next = Process32Next(snap.get(), &pe)) {
          if (_wcsicmp(std::data(pe.szExeFile), L"WeaselServer.exe") == 0)
            ++count;
        }
        return count;
      };
      if (!client_.echo() && mutex && mutex_error != ERROR_ALREADY_EXISTS &&
          !count_server_process()) {
        // launch_local_program does not wait for the child. Reconnect on the
        // next key/focus callback, not on a detached thread in another
        // apartment.
        weasel::launch_local_program(get_root_dir(), L"WeaselServer.exe");
      }
      reconnect_state_.reset_attempts();
    }
    if (!client_.echo()) {
      reconnect_state_.defer(::GetTickCount64());
      return false;
    }
  }
  reconnect_state_.reset();
  return true;
}
