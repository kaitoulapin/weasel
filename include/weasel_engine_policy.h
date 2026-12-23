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
#if defined(WEASEL_ENGINE_TEST_API)
WeaselEnginePolicy* weasel_policy_new();
void weasel_policy_free(WeaselEnginePolicy*);
void weasel_policy_load_apps(WeaselEnginePolicy*, const WeaselConfig*);
void weasel_policy_configure_client(const WeaselEnginePolicy*,
                                    const WeaselEngine*,
                                    RimeSessionId,
                                    const char*,
                                    int);
#endif
void weasel_policy_set_inline(const WeaselEngine*, RimeSessionId, int);
#if defined(WEASEL_ENGINE_TEST_API)
int weasel_policy_inline(WeaselEnginePolicy*,
                         const WeaselEngine*,
                         RimeSessionId,
                         int force,
                         int base);
#endif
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
#if defined(WEASEL_ENGINE_TEST_API)
int weasel_policy_schema_notice(const WeaselEnginePolicy*);
WeaselNotice weasel_policy_notice(const WeaselEnginePolicy*,
                                  const char* kind,
                                  const char* value,
                                  const char* option,
                                  int adding,
                                  int counting,
                                  int* show);
#endif
}
