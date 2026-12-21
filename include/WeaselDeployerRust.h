#pragma once

#include <stddef.h>
#include <stdint.h>

enum class WeaselDeployerAction : int {
  Configure = 0,
  Help = 1,
  Deploy = 2,
  Install = 3,
  Sync = 4,
  DictionaryDialog = 5,
  DictionaryHelp = 6,
  DictionaryUsageError = 7,
  DictionaryList = 8,
  DictionaryBackup = 9,
  DictionaryRestore = 10,
  DictionaryExport = 11,
  DictionaryImport = 12,
};

enum class WeaselDeployerHelp : int {
  DictionarySuffix = 0,
  Fallback = 1,
  DictionaryUsage = 2,
};

// Arguments exclude argv[0]. The host retains ownership of its UTF-16 argv.
extern "C" WeaselDeployerAction weasel_deployer_parse_cli(
    size_t argc, const wchar_t* const* argv);

// Static NUL-terminated UTF-8. The caller does not free it.
extern "C" const char* weasel_deployer_help_text(WeaselDeployerHelp kind);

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

// An opaque, uniquely owned maintenance connection. The name is borrowed
// UTF-16, without its terminator. A missing server returns nullptr.
struct WeaselMaintenanceClient;
extern "C" WeaselMaintenanceClient* weasel_deployer_ipc_connect(
    const wchar_t* name, size_t len);
extern "C" void weasel_deployer_ipc_send(WeaselMaintenanceClient* client,
                                        uint32_t command);
extern "C" void weasel_deployer_ipc_close(WeaselMaintenanceClient* client);
