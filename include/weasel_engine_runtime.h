#pragma once
#include <weasel_engine.h>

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
