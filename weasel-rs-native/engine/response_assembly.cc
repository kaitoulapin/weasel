module;
#include <windows.h>
#include <weasel_engine_abi.h>

module weasel.engine.adapter;
import std;
import weasel.style.snapshot;

namespace weasel::engine {
bool build_response(const WeaselEngine* engine,
                    WeaselSessionRegistry* registry,
                    uint32_t ipc_id,
                    const style_data::Style& style,
                    std::wstring& header,
                    std::wstring& body) {
  struct response_state {
    std::reference_wrapper<const style_data::Style> style;
    std::reference_wrapper<std::wstring> header;
    std::reference_wrapper<std::wstring> body;
    std::exception_ptr error;
  } state{std::cref(style), std::ref(header), std::ref(body), nullptr};
  const bool ok =
      weasel_engine_build_response(
          engine, registry, ipc_id, &style, &state,
          // Keep the native printf label format, also used by WeaselUI. This
          // bridge is only called for the PREVIEW_ALL mode with labels enabled.
          [](void* user, const wchar_t* label, size_t len, wchar_t* out,
             size_t capacity) noexcept {
            auto& state = *static_cast<response_state*>(user);
            try {
              const std::wstring text =
                  len ? std::wstring(label, len) : std::wstring();
              // Preserve the existing user-supplied printf label format.
              // NOLINTNEXTLINE(cppcoreguidelines-pro-type-vararg)
              return swprintf_s(
                  out, capacity,
                  style_data::wide_text(state.style.get().label_text_format)
                      .c_str(),
                  text.c_str());
            } catch (...) {
              state.error = std::current_exception();
              return -1;
            }
          },
          [](void* user, const wchar_t* header, size_t header_len,
             const wchar_t* body, size_t body_len) noexcept -> int {
            auto& state = *static_cast<response_state*>(user);
            try {
              state.header.get().assign(header, header_len);
              state.body.get().assign(body, body_len);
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
