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

DWORD PipeChannelBase::_ReadPipe(void* buffer, DWORD size, DWORD& read) {
  return ::ReadFile(pipe_.get(), buffer, size, &read, nullptr)
             ? ERROR_SUCCESS
             : ::GetLastError();
}

size_t PipeChannelBase::_WritePipe(size_t size, char* buffer) {
  DWORD written = 0;
  const DWORD bytes = static_cast<DWORD>(size);
  if (!::WriteFile(pipe_.get(), buffer, bytes, &written, nullptr))
    ThrowLastError();
  ::FlushFileBuffers(pipe_.get());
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
