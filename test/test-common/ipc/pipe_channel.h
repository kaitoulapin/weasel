#pragma once
#include <string>
#include <memory>
#include <windows.h>
#include <spanstream>
#include <wil/resource.h>

namespace weasel {

// Historical C++ client transport, retained only as a differential test oracle.
// Calls stay synchronous to TSF but the underlying overlapped I/O is bounded.
// Server channels now live in weasel-ipc.
class PipeChannelBase {
 public:
  using Stream = std::wospanstream;

 protected:
  struct ChannelContext {
    std::unique_ptr<char[]> buffer;
    std::unique_ptr<Stream> write_stream;
    bool has_body = false;
    bool received_body = false;

    explicit ChannelContext(size_t size)
        : buffer(std::make_unique<char[]>(size)) {}
  };

  explicit PipeChannelBase(std::wstring name, size_t size, DWORD timeout_ms);
  void begin_request(DWORD timeout_ms = 0) noexcept;

  bool _Ensure();
  void _Reconnect();
  size_t _WritePipe(size_t size, char* buffer);
  void _Receive(LPVOID message, size_t message_size);
  void _ResetContext() { context_.reset(); }

  ChannelContext* _GetContext() const {
    if (!context_)
      context_ = std::make_unique<ChannelContext>(buff_size);
    return context_.get();
  }

  wil::unique_hfile pipe_;
  const size_t buff_size;

 private:
  wil::unique_hfile _Connect();
  wil::unique_hfile _TryConnect();
  DWORD _ReadPipe(void* buffer, DWORD size, DWORD& read);
  DWORD transfer(bool write,
                 void* buffer,
                 DWORD size,
                 DWORD& transferred,
                 bool& issued);
  DWORD remaining() const noexcept;
  wil::unique_handle event_;
  const DWORD timeout_ms_;
  ULONGLONG deadline_ = 0;

  std::wstring pname_;
  mutable std::unique_ptr<ChannelContext> context_;
};

template <typename _TyMsg,
          typename _TyRes = DWORD,
          size_t _MsgSize = sizeof(_TyMsg),
          size_t _ResSize = sizeof(_TyRes)>
class PipeChannel : public PipeChannelBase {
 public:
  using Msg = _TyMsg;
  using Res = _TyRes;

  explicit PipeChannel(std::wstring name,
                       size_t size = 64 * 1024,
                       DWORD timeout_ms = 500)
      : PipeChannelBase(std::move(name), size, timeout_ms) {}

  bool Connect() {
    begin_request();
    return _Ensure();
  }
  bool Connected() const { return static_cast<bool>(pipe_); }
  bool has_response_data() const { return _GetContext()->received_body; }
  void Disconnect() {
    pipe_.reset();
    _ResetContext();
  }

  template <typename T>
  PipeChannel& operator<<(const T& value) {
    _GetContext()->has_body = true;
    _BufferWriteStream() << value;
    return *this;
  }

  Res Transact(Msg& message, DWORD timeout_ms = 0) {
    Send(message, timeout_ms);
    return Receive();
  }

  void ClearBufferStream() {
    auto ctx = _GetContext();
    ctx->has_body = false;
    ctx->write_stream.reset();
  }

  char* ReceiveBuffer() const {
    auto ctx = _GetContext();
    if (!ctx->received_body)
      memset(ctx->buffer.get(), 0, buff_size);
    return ctx->buffer.get();
  }

  template <typename Handler>
  bool HandleResponseData(const Handler& handler) {
    if (!handler || !_GetContext()->received_body)
      return false;
    return handler(reinterpret_cast<LPWSTR>(ReceiveBuffer()),
                   static_cast<UINT>(buff_size / sizeof(wchar_t)));
  }

  // The wire format remains one message: fixed header followed by UTF-16 data.
  void Send(Msg& message, DWORD timeout_ms = 0) {
    begin_request(timeout_ms);
    if (!_Ensure()) {
      Disconnect();
      throw static_cast<DWORD>(ERROR_PIPE_NOT_CONNECTED);
    }
    auto ctx = _GetContext();
    char* buffer = ctx->buffer.get();
    memcpy(buffer, &message, _MsgSize);
    size_t body_bytes = 0;
    if (ctx->has_body && ctx->write_stream) {
      auto pos = ctx->write_stream->tellp();
      if (pos != std::streampos(-1))
        body_bytes = static_cast<size_t>(pos) * sizeof(wchar_t);
    }
    const size_t size = _MsgSize + body_bytes;
    try {
      _WritePipe(size, buffer);
    } catch (...) {
      Disconnect();
      throw;
    }
    ClearBufferStream();
  }

  Res Receive() {
    Res response{};
    try {
      _Receive(&response, sizeof(response));
    } catch (...) {
      Disconnect();
      throw;
    }
    return response;
  }

 private:
  Stream& _BufferWriteStream() {
    auto ctx = _GetContext();
    if (!ctx->write_stream) {
      char* buffer = ctx->buffer.get() + _MsgSize;
      memset(buffer, 0, buff_size - _MsgSize);
      ctx->write_stream = std::make_unique<Stream>(
          std::span{reinterpret_cast<wchar_t*>(buffer),
                    (buff_size - _MsgSize) / sizeof(wchar_t)});
    }
    return *ctx->write_stream;
  }
};

}  // namespace weasel
