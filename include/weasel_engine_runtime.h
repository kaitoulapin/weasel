#pragma once
#include <weasel_engine_snapshot.h>

// Metadata is copied into the Rust runtime before the prepare call returns.
struct WeaselRuntimeTraits {
  const char* shared_data_dir;
  const char* user_data_dir;
  const char* prebuilt_data_dir;
  const char* distribution_name;
  const char* distribution_code_name;
  const char* distribution_version;
  const char* app_name;
  const char* log_dir;
};

struct WeaselNotificationView {
  const char* kind;
  const char* value;
  const char* label;
  const char* option_name;
};

extern "C" {
#if defined(WEASEL_ENGINE_TEST_API)
WeaselEngine* weasel_engine_prepare(const WeaselRuntimeTraits*);
int weasel_engine_start(WeaselEngine*);
void weasel_engine_stop(WeaselEngine*);
int weasel_engine_visit_notification(const WeaselEngine*,
                                     RimeSessionId,
                                     void*,
                                     void (*)(void*,
                                              const WeaselNotificationView*));
#endif
}

namespace weasel::engine {
#if defined(WEASEL_ENGINE_TEST_API)
template <typename Fn>
bool WithNotification(const WeaselEngine* engine, Fn&& fn) {
  return Visit(weasel_engine_visit_notification, engine, 0,
               std::forward<Fn>(fn));
}
#endif
}  // namespace weasel::engine
