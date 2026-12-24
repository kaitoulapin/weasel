#pragma once
#include <weasel_engine_config.h>

struct WeaselEnginePolicy;
enum class WeaselNotice : int {
  None,
  DeployStart,
  DeploySuccess,
  DeployFailure,
  Schema,
  Option,
  Ascii,
  FullShape
};

inline void weasel_policy_set_inline(const WeaselEngine* engine,
                                     RimeSessionId id,
                                     bool value) noexcept {
  if (engine)
    policy_set_inline(*engine, id, value);
}
inline bool weasel_policy_apply_inline(WeaselEnginePolicy* policy,
                                       const WeaselEngine* engine,
                                       RimeSessionId id,
                                       bool force,
                                       bool base,
                                       bool current,
                                       bool has_ui) noexcept {
  return policy && engine ? policy_apply_inline(*policy, *engine, id, force,
                                                base, current, has_ui)
                          : current;
}
inline void weasel_policy_load_notifications(WeaselEnginePolicy* policy,
                                             const WeaselConfig* config,
                                             bool initialize) noexcept {
  if (policy && config)
    policy_load_notifications(*policy, *config, initialize);
}
