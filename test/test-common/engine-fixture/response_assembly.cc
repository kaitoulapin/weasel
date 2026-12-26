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
                    std::wstring& body,
                    std::uint8_t independent_render_mode) {
  struct response_state {
    std::reference_wrapper<std::wstring> header;
    std::reference_wrapper<std::wstring> body;
    std::exception_ptr error;
  } state{std::ref(header), std::ref(body), nullptr};
  const bool ok =
      weasel_engine_build_response(
          engine, registry, ipc_id, &style, independent_render_mode, &state,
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
