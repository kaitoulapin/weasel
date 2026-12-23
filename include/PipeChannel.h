#pragma once
#include <string>
#include <memory>
#include <windows.h>
#include <spanstream>
#include <wil/resource.h>

namespace weasel {

// Each channel owns one connection and its buffers. Client channels belong
// to their TSF apartment; server channels belong to their connection worker.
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

  explicit PipeChannelBase(std::wstring name, size_t size);
  PipeChannelBase(wil::unique_hfile pipe, HANDLE stop_event, size_t size);

  bool _Ensure();
  void _Reconnect();
  size_t _WritePipe(size_t size, char* buffer);
  void _Receive(LPVOID message, size_t message_size);
  bool _IsServer() const { return stop_event_ != nullptr; }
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
  DWORD _CompleteIo(BOOL success, OVERLAPPED& operation, DWORD& transferred);

  std::wstring pname_;
  // Borrowed stop event outlives all server connections.
  HANDLE stop_event_ = nullptr;
  wil::unique_handle io_event_;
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

  explicit PipeChannel(std::wstring name, size_t size = 64 * 1024)
      : PipeChannelBase(std::move(name), size) {}
  PipeChannel(wil::unique_hfile pipe,
              HANDLE stop_event,
              size_t size = 64 * 1024)
      : PipeChannelBase(std::move(pipe), stop_event, size) {}

  bool Connect() { return _Ensure(); }
  bool Connected() const { return static_cast<bool>(pipe_); }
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

  Res Transact(Msg& message) {
    if (!_Ensure())
      throw static_cast<DWORD>(ERROR_PIPE_NOT_CONNECTED);
    Send(message);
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
  void Send(Msg& message) {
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
      // Only clients reconnect. A server response belongs to exactly one peer.
      if (_IsServer())
        throw;
      _Reconnect();
      _WritePipe(size, buffer);
    }
    ClearBufferStream();
  }

  Res Receive() {
    Res response{};
    _Receive(&response, sizeof(response));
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
