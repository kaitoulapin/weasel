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

extern "C" {
void weasel_policy_set_inline(const WeaselEngine*, RimeSessionId, int);
int weasel_policy_apply_inline(WeaselEnginePolicy*,
                               const WeaselEngine*,
                               RimeSessionId,
                               int force,
                               int base,
                               int current,
                               int has_ui);
void weasel_policy_load_notifications(WeaselEnginePolicy*,
                                      const WeaselConfig*,
                                      int initialize);
}
