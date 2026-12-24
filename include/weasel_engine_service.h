#pragma once
#include <weasel_engine_presentation.h>

struct WeaselServiceOptions {
  int deployer_running;
  int resume_only;
  int render;
  int dark;
};

struct WeaselServiceStart {
  WeaselServiceState state;
  int attempted;
  int style_loaded;
};

extern "C" {
int weasel_service_initialize(WeaselEngine*,
                              WeaselSessionRegistry*,
                              WeaselEnginePolicy*,
                              WeaselPresentation*,
                              const WeaselServiceOptions*,
                              WeaselServiceStart*,
                              void*,
                              WeaselApplyStyle);
}

inline WeaselServiceState weasel_service_stop(
    WeaselEngine* engine,
    WeaselSessionRegistry* registry) noexcept {
  return engine && registry ? engine_service_stop(*engine, *registry)
                            : WeaselServiceState::Failed;
}
inline WeaselServiceState weasel_service_state(
    const WeaselEngine* engine) noexcept {
  return engine ? engine_service_state(*engine) : WeaselServiceState::Failed;
}

namespace weasel::engine {
// Native rendering only; the service holds the independent Rust owner borrows.
template <typename Style>
WeaselServiceStart StartService(WeaselEngine* engine,
                                WeaselSessionRegistry* sessions,
                                WeaselEnginePolicy* policy,
                                WeaselPresentation* presentation,
                                const WeaselServiceOptions& options,
                                WeaselServiceState& state,
                                Style&& style) {
  auto unused = [](WeaselSchemaIcon, const char*) {};
  StyleVisitor<std::remove_reference_t<Style>, decltype(unused)> visitor{
      style, unused, nullptr};
  WeaselServiceStart result{WeaselServiceState::Failed, 1, 0};
  weasel_service_initialize(engine, sessions, policy, presentation, &options,
                            &result, &visitor, decltype(visitor)::Apply);
  // Keep the native read-only fast-path state current even if rendering threw.
  state = result.state;
  visitor.Rethrow();
  return result;
}
}  // namespace weasel::engine
