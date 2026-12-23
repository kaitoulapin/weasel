#pragma once
#include <exception>
#include <type_traits>
#include <utility>
#include <weasel_engine.h>

namespace weasel::engine {
#if defined(WEASEL_ENGINE_TEST_API)
// Keep C++ exception propagation on the C++ side of the ABI. Rust always
// sees the visitor return normally and drops its native snapshot first.
template <typename View, typename Fn>
bool Visit(int (*read)(const WeaselEngine*,
                       RimeSessionId,
                       void*,
                       void (*)(void*, const View*)),
           const WeaselEngine* engine,
           RimeSessionId id,
           Fn&& fn) {
  struct State {
    std::remove_reference_t<Fn>& callback;
    std::exception_ptr error;
  } state{fn, nullptr};
  const bool found =
      read(engine, id, &state, [](void* user, const View* view) noexcept {
        auto& state = *static_cast<State*>(user);
        try {
          state.callback(*view);
        } catch (...) {
          state.error = std::current_exception();
        }
      }) != 0;
  if (state.error)
    std::rethrow_exception(state.error);
  return found;
}

template <typename Fn>
bool WithCommit(const WeaselEngine* engine, RimeSessionId id, Fn&& fn) {
  return Visit(weasel_engine_visit_commit, engine, id, std::forward<Fn>(fn));
}
template <typename Fn>
bool WithStatus(const WeaselEngine* engine, RimeSessionId id, Fn&& fn) {
  return Visit(weasel_engine_visit_status, engine, id, std::forward<Fn>(fn));
}
template <typename Fn>
bool WithContext(const WeaselEngine* engine, RimeSessionId id, Fn&& fn) {
  return Visit(weasel_engine_visit_context, engine, id, std::forward<Fn>(fn));
}
#endif
}  // namespace weasel::engine
