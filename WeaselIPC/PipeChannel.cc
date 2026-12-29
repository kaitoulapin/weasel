#include <windows.h>
#include <PipeChannel.h>

import std;

using namespace weasel;

namespace {
[[noreturn]] void ThrowLastError() {
  throw ::GetLastError();
}
}  // namespace

PipeChannelBase::PipeChannelBase(std::wstring name,
                                 size_t size,
                                 DWORD timeout_ms)
    : buff_size(size), timeout_ms_(timeout_ms), pname_(std::move(name)) {}

void PipeChannelBase::begin_request(DWORD timeout_ms) noexcept {
  deadline_ = ::GetTickCount64() + (timeout_ms ? timeout_ms : timeout_ms_);
}

DWORD PipeChannelBase::remaining() const noexcept {
  const auto now = ::GetTickCount64();
  return now < deadline_ ? static_cast<DWORD>(deadline_ - now) : 0;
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
  while (!(pipe = _TryConnect())) {
    const auto time = remaining();
    if (time == 0)
      throw static_cast<DWORD>(ERROR_TIMEOUT);
    if (!::WaitNamedPipeW(pname_.c_str(), time))
      ThrowLastError();
  }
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
                    OPEN_EXISTING, FILE_FLAG_OVERLAPPED, nullptr);
  if (handle != INVALID_HANDLE_VALUE)
    return wil::unique_hfile(handle);
  const DWORD error = ::GetLastError();
  if (error != ERROR_PIPE_BUSY)
    throw error;
  return {};
}

DWORD PipeChannelBase::transfer(bool write,
                                void* buffer,
                                DWORD size,
                                DWORD& transferred,
                                bool& issued) {
  issued = false;
  transferred = 0;
  // Do not submit a new write past its deadline. A reply may already be
  // buffered while this host thread was descheduled; attempt the read
  // with a zero wait so an available acknowledgement is not discarded.
  if (write && remaining() == 0)
    return ERROR_TIMEOUT;
  if (!event_) {
    event_.reset(::CreateEventW(nullptr, TRUE, FALSE, nullptr));
    if (!event_)
      return ::GetLastError();
  }
  if (!::ResetEvent(event_.get()))
    return ::GetLastError();
  OVERLAPPED operation{};
  operation.hEvent = event_.get();
  const BOOL completed =
      write ? ::WriteFile(pipe_.get(), buffer, size, nullptr, &operation)
            : ::ReadFile(pipe_.get(), buffer, size, nullptr, &operation);
  if (!completed) {
    const DWORD error = ::GetLastError();
    if (error != ERROR_IO_PENDING && error != ERROR_MORE_DATA)
      return error;  // The operation was not accepted by the pipe.
    issued = true;
    if (error == ERROR_IO_PENDING) {
      const DWORD wait = ::WaitForSingleObject(event_.get(), remaining());
      if (wait != WAIT_OBJECT_0) {
        const DWORD failure =
            wait == WAIT_TIMEOUT ? ERROR_TIMEOUT : ::GetLastError();
        // Cancel and drain before operation or its buffer can leave scope,
        // even if the native request won the race against cancellation.
        ::CancelIoEx(pipe_.get(), &operation);
        const BOOL reaped = ::GetOverlappedResult(
            pipe_.get(), &operation, &transferred, TRUE);
        const DWORD reaped_error = reaped ? ERROR_SUCCESS : ::GetLastError();
        // A read may have completed before this thread ran or won the
        // cancellation race. Its bytes belong to this outstanding request;
        // accept them, but never resubmit a timed-out write.
        if (!write && wait == WAIT_TIMEOUT &&
            (reaped_error == ERROR_SUCCESS || reaped_error == ERROR_MORE_DATA))
          return reaped_error;
        return failure;
      }
    }
  }
  issued = true;
  // ERROR_MORE_DATA is an ordinary message-mode partial read: the bytes
  // transferred are returned even though the result is false.
  return ::GetOverlappedResult(pipe_.get(), &operation, &transferred, FALSE)
             ? ERROR_SUCCESS
             : ::GetLastError();
}

DWORD PipeChannelBase::_ReadPipe(void* buffer, DWORD size, DWORD& read) {
  bool issued = false;
  return transfer(false, buffer, size, read, issued);
}

size_t PipeChannelBase::_WritePipe(size_t size, char* buffer) {
  DWORD written = 0;
  bool issued = false;
  const DWORD bytes = static_cast<DWORD>(size);
  auto error = transfer(true, buffer, bytes, written, issued);
  // Only an immediately rejected write may be retried after disconnect.
  // A queued write or a lost reply may already have changed the engine.
  if (!issued && (error == ERROR_BROKEN_PIPE || error == ERROR_NO_DATA ||
                  error == ERROR_PIPE_NOT_CONNECTED)) {
    _Reconnect();
    error = transfer(true, buffer, bytes, written, issued);
  }
  if (error != ERROR_SUCCESS)
    throw error;
  if (written != bytes)
    throw static_cast<DWORD>(ERROR_WRITE_FAULT);
  // Waiting for the reply provides the required ordering. FlushFileBuffers
  // would wait indefinitely for the server to consume the request.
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
