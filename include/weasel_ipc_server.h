#pragma once

#include <windows.h>
#include <cstddef>
#include <cstdint>

extern "C" {

struct WeaselPipeStop;
std::uint32_t weasel_pipe_stop_create(WeaselPipeStop** output);
void weasel_pipe_stop_request(const WeaselPipeStop* stop);
void weasel_pipe_stop_free(WeaselPipeStop* stop);

// The callback owns neither the incoming bytes nor the reply writer.
// Both stay valid only during this synchronous invocation.
using WeaselPipeHandler = int (*)(const void* context,
                                  std::uint32_t command,
                                  std::uint32_t parameter,
                                  std::uint32_t session_id,
                                  const std::uint8_t* body,
                                  std::size_t body_len,
                                  void* reply);

std::uint32_t weasel_pipe_listen(const wchar_t* name,
                                 std::size_t name_len,
                                 int weasel_security,
                                 const WeaselPipeStop* stop,
                                 WeaselPipeHandler handler,
                                 const void* context);
std::uint32_t weasel_pipe_append_reply(void* reply,
                                       const wchar_t* body,
                                       std::size_t len);
std::uint32_t weasel_pipe_send_reply(void* reply, std::uint32_t result);
}
