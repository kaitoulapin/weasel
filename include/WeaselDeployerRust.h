#pragma once

#include <stddef.h>

struct WeaselDeployerSettings {
  const char* shared_data_dir;
  const char* user_data_dir;
  const char* log_dir;
  const char* distribution_name;
  const char* distribution_code_name;
  const char* distribution_version;
  const char* app_name;
};

// kind: 0 = dictionary name, 1 = diagnostic. Text is borrowed UTF-8.
using WeaselDeployerWrite = int (*)(void*, int, const char*, size_t);

extern "C" int weasel_deployer_list_user_dictionaries(
    const WeaselDeployerSettings* settings,
    void* context,
    WeaselDeployerWrite write);
