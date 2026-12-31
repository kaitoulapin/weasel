#pragma once
#include <cstddef>
#include <cstdint>

// The only production native transport operation: append UTF-16 to the scoped
// reply writer received from Rust. Rust owns framing and sending.
extern "C" std::uint32_t weasel_pipe_append_reply(void* reply,
                                                  const wchar_t* body,
                                                  std::size_t len);
