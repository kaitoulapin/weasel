#include "stdafx.h"
#include <RimeWithWeasel.h>
#include <weasel_archive.h>
#include <weasel_engine_response.h>
#include <exception>

namespace weasel::engine {
bool BuildResponse(const WeaselEngine* engine,
                   WeaselSessionRegistry* registry,
                   uint32_t ipc_id,
                   const UIStyle& style,
                   std::wstring& header,
                   std::wstring& body) {
  static_assert(sizeof(wchar_t) == sizeof(uint16_t));
  const WeaselAssemblyOptions options{
      WideText(style.mark_text),  static_cast<int>(style.preedit_type),
      style.label_font_point > 0, style.comment_font_point > 0,
      style.inline_preedit,       style.reserve_mark_space};
  struct State {
    const UIStyle& style;
    std::wstring& header;
    std::wstring& body;
    std::wstring encoded_style;
    std::exception_ptr error;
  } state{style, header, body, {}, nullptr};
  const bool ok =
      weasel_engine_build_response(
          engine, registry, ipc_id, &options, &state,
          // Keep the native printf label format, also used by WeaselUI. This
          // bridge is only called for the PREVIEW_ALL mode with labels enabled.
          [](void* user, const wchar_t* label, size_t len, wchar_t* out,
             size_t capacity) noexcept {
            auto& state = *static_cast<State*>(user);
            try {
              const std::wstring text =
                  len ? std::wstring(label, len) : std::wstring();
              return swprintf_s(out, capacity,
                                state.style.label_text_format.c_str(),
                                text.c_str());
            } catch (...) {
              state.error = std::current_exception();
              return -1;
            }
          },
          [](void* user, WeaselWideText* result) noexcept -> int {
            auto& state = *static_cast<State*>(user);
            try {
              if (!archive::EncodeStyle(state.style, state.encoded_style))
                return 0;
              *result = WideText(state.encoded_style);
              return 1;
            } catch (...) {
              state.error = std::current_exception();
              return 0;
            }
          },
          [](void* user, const wchar_t* header, size_t header_len,
             const wchar_t* body, size_t body_len) noexcept -> int {
            auto& state = *static_cast<State*>(user);
            try {
              state.header.assign(header, header_len);
              state.body.assign(body, body_len);
              return 1;
            } catch (...) {
              state.error = std::current_exception();
              return 0;
            }
          }) != 0;
  if (state.error)
    std::rethrow_exception(state.error);
  return ok;
}
}  // namespace weasel::engine

bool RimeWithWeaselHandler::_Respond(WeaselSessionId ipc_id, EatLine eat) {
  std::wstring header, body;
  return weasel::engine::BuildResponse(m_engine.get(), m_sessions.get(), ipc_id,
                                       get_session_style(ipc_id), header,
                                       body) &&
         eat(header) && eat(body);
}
