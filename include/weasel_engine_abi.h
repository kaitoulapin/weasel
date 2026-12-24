#pragma once
// Native ABI declarations only. Generated CXX types stay in the global module
// fragment, while C++ adapters are exported by weasel.engine.adapter.
#include <cstddef>
#include <cstdint>
#include <rime_api.h>
#include <weasel_engine_bridge.h>
#include <weasel_style_bridge.h>
#include <weasel_engine_binding.h>

// Read-only status view borrowed during native presentation.
struct WeaselStatusView {
  const char* schema_id;
  const char* schema_name;
  int ascii_mode, composing, disabled, full_shape;
  int simplified, traditional, ascii_punct;
};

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

enum class WeaselSchemaChange : int { Unchanged, Selector, Reload };
enum class WeaselStyleLayer : int { Base, Schema, Colors };
enum class WeaselSchemaIcon : int { Native, Ascii, Full, Half };

struct WeaselNoticeView {
  WeaselNotice notice;
  int show;
  int timeout;
  const char* label;
};

using WeaselApplyStyle = int (*)(void*,
                                 const WeaselConfig*,
                                 WeaselStyleLayer,
                                 const char*);
using WeaselApplyIcon = int (*)(void*, WeaselSchemaIcon, const char*);

extern "C" {
int weasel_presentation_visit_status(WeaselPresentation*,
                                     WeaselSessionRegistry*,
                                     const WeaselEngine*,
                                     uint32_t,
                                     RimeSessionId,
                                     void*,
                                     void (*)(void*,
                                              const WeaselStatusView*,
                                              WeaselSchemaChange));
int weasel_presentation_session_style(WeaselPresentation*,
                                      WeaselSessionRegistry*,
                                      const WeaselEngine*,
                                      uint32_t,
                                      int,
                                      void*,
                                      int (*)(void*,
                                              RimeSessionId,
                                              const char*));
int weasel_presentation_visit_notice(const WeaselPresentation*,
                                     const WeaselEnginePolicy*,
                                     const WeaselEngine*,
                                     int adding,
                                     int counting,
                                     void*,
                                     void (*)(void*, const WeaselNoticeView*));
void weasel_presentation_base(WeaselPresentation*,
                              const WeaselConfig*,
                              int dark,
                              void*,
                              WeaselApplyStyle);
void weasel_presentation_schema(const WeaselPresentation*,
                                const WeaselEngine*,
                                const char*,
                                void*,
                                WeaselApplyStyle,
                                WeaselApplyIcon);
}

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
  int maintenance_completed;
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

extern "C" int weasel_engine_build_response(
    const WeaselEngine*,
    WeaselSessionRegistry*,
    uint32_t,
    const weasel::style_data::Style*,
    void*,
    int (*)(void*, const wchar_t*, size_t, wchar_t*, size_t),
    int (*)(void*, const wchar_t*, size_t, const wchar_t*, size_t));
