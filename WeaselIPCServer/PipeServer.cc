#include "stdafx.h"

#include <WeaselPipeServer.h>
#include <algorithm>
#include <thread>
#include <vector>

namespace weasel {
namespace {
wil::unique_hfile Accept(const std::wstring& name,
                         SECURITY_ATTRIBUTES* security,
                         HANDLE stop) {
  wil::unique_hfile pipe(::CreateNamedPipeW(
      name.c_str(), PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED,
      PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE | PIPE_WAIT,
      PIPE_UNLIMITED_INSTANCES, 64 * 1024, 64 * 1024, 0, security));
  if (!pipe)
    throw ::GetLastError();

  wil::unique_handle event(::CreateEventW(nullptr, TRUE, FALSE, nullptr));
  if (!event)
    throw ::GetLastError();
  OVERLAPPED operation{};
  operation.hEvent = event.get();
  if (::ConnectNamedPipe(pipe.get(), &operation))
    return pipe;

  const DWORD error = ::GetLastError();
  if (error == ERROR_PIPE_CONNECTED)
    return pipe;
  if (error != ERROR_IO_PENDING)
    throw error;

  const HANDLE events[] = {stop, event.get()};
  DWORD transferred = 0;
  if (::WaitForMultipleObjects(2, events, FALSE, INFINITE) !=
      WAIT_OBJECT_0 + 1) {
    ::CancelIoEx(pipe.get(), &operation);
    ::GetOverlappedResult(pipe.get(), &operation, &transferred, TRUE);
    return {};
  }
  if (!::GetOverlappedResult(pipe.get(), &operation, &transferred, FALSE))
    throw ::GetLastError();
  return pipe;
}
}  // namespace

PipeServer::PipeServer(std::wstring name, SECURITY_ATTRIBUTES* security)
    : name_(std::move(name)), security_(security) {}

void PipeServer::Listen(std::stop_token stop, const ServerHandler& handler) {
  wil::unique_handle stopped(::CreateEventW(nullptr, TRUE, FALSE, nullptr));
  if (!stopped)
    throw ::GetLastError();
  std::stop_callback wake(stop, [&] { ::SetEvent(stopped.get()); });

  std::vector<std::jthread> workers;
  // Signal before joining, including when thread creation or allocation fails.
  auto cancel_workers = wil::scope_exit([&] { ::SetEvent(stopped.get()); });
  while (!stop.stop_requested()) {
    try {
      auto pipe = Accept(name_, security_, stopped.get());
      if (!pipe || stop.stop_requested())
        break;
      std::erase_if(workers, [](std::jthread& worker) {
        return ::WaitForSingleObject(worker.native_handle(), 0) ==
               WAIT_OBJECT_0;
      });
      workers.emplace_back([pipe = std::move(pipe), &handler,
                            stop_event = stopped.get(), stop]() mutable {
        try {
          PipeConnection connection(std::move(pipe), stop_event);
          while (!stop.stop_requested()) {
            const auto message = connection.Receive();
            if (stop.stop_requested())
              break;
            handler(message, connection);
          }
        } catch (...) {
          // A closed or cancelled pipe terminates only this connection.
        }
      });
    } catch (DWORD) {
      // Avoid a hot retry loop when the pipe cannot be created.
      if (::WaitForSingleObject(stopped.get(), 50) == WAIT_OBJECT_0)
        break;
    }
  }
}

}  // namespace weasel
