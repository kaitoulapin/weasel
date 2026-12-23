#pragma once
#include <cstddef>
#include <cstdint>
#include <string>
#include <weasel_session_registry.h>
#include <WeaselIPCData.h>

struct WeaselWideText {
  const wchar_t* data = nullptr;
  size_t len = 0;
};

struct WeaselResponseView {
  WeaselWideText commit, schema, preedit, suffix, candidates, style;
  uint32_t status_flags = 0;
  int context_action = 0;
  int cursor_present = 0;
  int cursor[3] = {};
  int inline_preedit = 0;
  int reserve_mark_space = 0;
};

struct WeaselResponseLengths {
  size_t header, body;
};

#if defined(WEASEL_ENGINE_TEST_API)
extern "C" int weasel_response_encode(const WeaselResponseView*,
                                      wchar_t*,
                                      size_t,
                                      wchar_t*,
                                      size_t,
                                      WeaselResponseLengths*);
#endif

struct WeaselAssemblyOptions {
  WeaselWideText mark;
  int preedit_type, label_enabled, comment_enabled, inline_preedit,
      reserve_mark_space;
};

extern "C" int weasel_engine_build_response(
    const WeaselEngine*,
    WeaselSessionRegistry*,
    uint32_t,
    const WeaselAssemblyOptions*,
    void*,
    int (*)(void*, const wchar_t*, size_t, wchar_t*, size_t),
    int (*)(void*, WeaselWideText*),
    int (*)(void*, const wchar_t*, size_t, const wchar_t*, size_t));

namespace weasel::engine {
// Collect API snapshots, assemble the legacy payload and synchronize style.
bool BuildResponse(const WeaselEngine*,
                   WeaselSessionRegistry*,
                   uint32_t,
                   const UIStyle&,
                   std::wstring&,
                   std::wstring&);

inline WeaselWideText WideText(const std::wstring& value) {
  return {value.data(), value.size()};
}

#if defined(WEASEL_ENGINE_TEST_API)
// Allocate directly in the caller's strings; Rust only borrows buffers.
inline bool EncodeResponse(const WeaselResponseView& view,
                           std::wstring& header,
                           std::wstring& body) {
  static_assert(sizeof(wchar_t) == sizeof(uint16_t));
  header.resize(64);
  body.resize(512 + 2 * (view.commit.len + view.preedit.len) + view.schema.len +
              view.suffix.len + view.candidates.len + view.style.len);
  WeaselResponseLengths lengths{};
  if (!weasel_response_encode(&view, header.data(), header.size(), body.data(),
                              body.size(), &lengths))
    return false;
  header.resize(lengths.header);
  body.resize(lengths.body);
  return true;
}
#endif
}  // namespace weasel::engine
