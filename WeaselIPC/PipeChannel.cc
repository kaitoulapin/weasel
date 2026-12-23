#include <windows.h>
#include <PipeChannel.h>

import std;

using namespace weasel;

namespace {
[[noreturn]] void ThrowLastError() {
  throw ::GetLastError();
}
}  // namespace

PipeChannelBase::PipeChannelBase(std::wstring name, size_t size)
    : buff_size(size), pname_(std::move(name)) {}

PipeChannelBase::PipeChannelBase(wil::unique_hfile pipe,
                                 HANDLE stop_event,
                                 size_t size)
    : pipe_(std::move(pipe)),
      buff_size(size),
      stop_event_(stop_event),
      io_event_(::CreateEventW(nullptr, TRUE, FALSE, nullptr)) {
  if (!io_event_)
    ThrowLastError();
}

bool PipeChannelBase::_Ensure() {
  try {
    if (!pipe_)
      pipe_ = _Connect();
    return static_cast<bool>(pipe_);
  } catch (DWORD) {
    return false;
  }
}

wil::unique_hfile PipeChannelBase::_Connect() {
  wil::unique_hfile pipe;
  while (!(pipe = _TryConnect()))
    ::WaitNamedPipeW(pname_.c_str(), 500);
  DWORD mode = PIPE_READMODE_MESSAGE;
  if (!::SetNamedPipeHandleState(pipe.get(), &mode, nullptr, nullptr))
    ThrowLastError();
  return pipe;
}

void PipeChannelBase::_Reconnect() {
  pipe_.reset();
  if (!_Ensure())
    throw static_cast<DWORD>(ERROR_PIPE_NOT_CONNECTED);
}

wil::unique_hfile PipeChannelBase::_TryConnect() {
  const HANDLE handle =
      ::CreateFileW(pname_.c_str(), GENERIC_READ | GENERIC_WRITE, 0, nullptr,
                    OPEN_EXISTING, 0, nullptr);
  if (handle != INVALID_HANDLE_VALUE)
    return wil::unique_hfile(handle);
  const DWORD error = ::GetLastError();
  if (error != ERROR_PIPE_BUSY)
    throw error;
  return {};
}

DWORD PipeChannelBase::_CompleteIo(BOOL success,
                                   OVERLAPPED& operation,
                                   DWORD& transferred) {
  if (!success) {
    const DWORD error = ::GetLastError();
    if (error != ERROR_IO_PENDING && error != ERROR_MORE_DATA)
      return error;
    if (error == ERROR_IO_PENDING) {
      const HANDLE events[] = {stop_event_, io_event_.get()};
      const DWORD result = ::WaitForMultipleObjects(2, events, FALSE, INFINITE);
      if (result != WAIT_OBJECT_0 + 1) {
        // Drain the operation before OVERLAPPED or the buffer leaves scope.
        const DWORD wait_error = result == WAIT_OBJECT_0
                                     ? ERROR_OPERATION_ABORTED
                                     : ::GetLastError();
        ::CancelIoEx(pipe_.get(), &operation);
        ::GetOverlappedResult(pipe_.get(), &operation, &transferred, TRUE);
        return wait_error;
      }
    }
  }
  if (!::GetOverlappedResult(pipe_.get(), &operation, &transferred, FALSE))
    return ::GetLastError();
  return ERROR_SUCCESS;
}

DWORD PipeChannelBase::_ReadPipe(void* buffer, DWORD size, DWORD& read) {
  if (!_IsServer()) {
    return ::ReadFile(pipe_.get(), buffer, size, &read, nullptr)
               ? ERROR_SUCCESS
               : ::GetLastError();
  }
  if (::WaitForSingleObject(stop_event_, 0) == WAIT_OBJECT_0)
    return ERROR_OPERATION_ABORTED;
  ::ResetEvent(io_event_.get());
  OVERLAPPED operation{};
  operation.hEvent = io_event_.get();
  const BOOL success = ::ReadFile(pipe_.get(), buffer, size, &read, &operation);
  return _CompleteIo(success, operation, read);
}

size_t PipeChannelBase::_WritePipe(size_t size, char* buffer) {
  DWORD written = 0;
  const DWORD bytes = static_cast<DWORD>(size);
  if (_IsServer()) {
    ::ResetEvent(io_event_.get());
    OVERLAPPED operation{};
    operation.hEvent = io_event_.get();
    const BOOL success =
        ::WriteFile(pipe_.get(), buffer, bytes, &written, &operation);
    const DWORD error = _CompleteIo(success, operation, written);
    if (error != ERROR_SUCCESS)
      throw error;
    // FlushFileBuffers would wait indefinitely for a client that stops reading.
    // A completed message-mode write already transfers the entire frame.
  } else {
    if (!::WriteFile(pipe_.get(), buffer, bytes, &written, nullptr))
      ThrowLastError();
    ::FlushFileBuffers(pipe_.get());
  }
  if (written != bytes)
    throw static_cast<DWORD>(ERROR_WRITE_FAULT);
  return written;
}

void PipeChannelBase::_Receive(LPVOID message, size_t message_size) {
  DWORD read = 0;
  DWORD error = _ReadPipe(message, static_cast<DWORD>(message_size), read);
  if (error != ERROR_SUCCESS && error != ERROR_MORE_DATA)
    throw error;
  if (read != message_size)
    throw static_cast<DWORD>(ERROR_INVALID_DATA);

  auto ctx = _GetContext();
  ctx->received_body = error == ERROR_MORE_DATA;
  if (error == ERROR_MORE_DATA) {
    memset(ctx->buffer.get(), 0, buff_size);
    error = _ReadPipe(ctx->buffer.get(), static_cast<DWORD>(buff_size), read);
    if (error != ERROR_SUCCESS)
      throw error;
  } else {
    // A header-only response never inherits payload from the previous frame.
    memset(ctx->buffer.get(), 0, sizeof(wchar_t));
  }
  ctx->has_body = false;
  ctx->write_stream.reset();
}
