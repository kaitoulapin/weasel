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

// kind: 0 = output line, 1 = diagnostic. Text is borrowed UTF-8.
using WeaselDeployerWrite = int (*)(void*, int, const char*, size_t);

extern "C" int weasel_deployer_list_user_dictionaries(
    const WeaselDeployerSettings* settings,
    void* context,
    WeaselDeployerWrite write);

extern "C" int weasel_deployer_backup_user_dictionary(
    const WeaselDeployerSettings* settings,
    const char* name,
    void* context,
    WeaselDeployerWrite write);

enum class WeaselDictionaryTransfer : int {
  Restore = 0,
  Export = 1,
  Import = 2,
};

extern "C" int weasel_deployer_transfer_user_dictionary(
    const WeaselDeployerSettings* settings,
    WeaselDictionaryTransfer operation,
    const char* name,
    const char* file,
    void* context,
    WeaselDeployerWrite write);

// Runs after librime is initialized, before any maintenance tasks. Return
// nonzero to proceed. The host owns any acquired maintenance resources.
using WeaselPrepareWorkspace = int (*)(void*);

extern "C" int weasel_deployer_update_workspace(
    const WeaselDeployerSettings* settings,
    void* context,
    WeaselPrepareWorkspace prepare,
    WeaselDeployerWrite write);

// Waits for the native worker before returning. A zero exit status means
// librime accepted the request, not that every background task succeeded.
extern "C" int weasel_deployer_sync_user_data(
    const WeaselDeployerSettings* settings,
    void* context,
    WeaselPrepareWorkspace prepare,
    WeaselDeployerWrite write);
