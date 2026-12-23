#pragma once
#include <cstdint>
#include <cstddef>
#include <rime_api.h>

// Borrowed from Rust's Server Runtime by native presentation.
struct WeaselEngine;
extern "C" {
int weasel_engine_option(const WeaselEngine* engine,
                         RimeSessionId id,
                         const char* name);
}

// Read-only status view borrowed during native presentation.
struct WeaselStatusView {
  const char* schema_id;
  const char* schema_name;
  int ascii_mode, composing, disabled, full_shape;
  int simplified, traditional, ascii_punct;
};
