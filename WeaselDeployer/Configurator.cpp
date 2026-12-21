#include "stdafx.h"
#include "WeaselDeployer.h"
#include "Configurator.h"
#include "SwitcherSettingsDialog.h"
#include "UIStyleSettings.h"
#include "UIStyleSettingsDialog.h"
#include "DictManagementDialog.h"
#include <WeaselConstants.h>
#ifdef WEASEL_RUST_DEPLOYER
#include <WeaselDeployerRust.h>
#endif
#include <WeaselIPC.h>
#include <WeaselIPCData.h>
#include <WeaselUtility.h>
#pragma warning(disable : 4005)
#include <rime_api.h>
#include <rime_levers_api.h>
#pragma warning(default : 4005)
#include <filesystem>
#include <fstream>
#include <iostream>
#include <memory>
#include "WeaselDeployer.h"

namespace {

#ifdef WEASEL_RUST_DEPLOYER
// The GUI still owns the timing of maintenance and the shared mutex. Only
// the transport is Rust; use the native pipe name and command definitions.
class DeployerMaintenanceClient {
 public:
  bool Connect() {
    if (!client_) {
      const auto name = weasel::GetPipeName();
      client_.reset(weasel_deployer_ipc_connect(name.data(), name.size()));
    }
    return client_ != nullptr;
  }

  void StartMaintenance() {
    weasel_deployer_ipc_send(client_.get(), WEASEL_IPC_START_MAINTENANCE);
  }

  void EndMaintenance() {
    weasel_deployer_ipc_send(client_.get(), WEASEL_IPC_END_MAINTENANCE);
  }

 private:
  std::unique_ptr<WeaselMaintenanceClient, decltype(&weasel_deployer_ipc_close)>
      client_{nullptr, weasel_deployer_ipc_close};
};

static_assert(sizeof(weasel::PipeMessage) == 12);
static_assert(WEASEL_IPC_START_MAINTENANCE == 0x8009);
static_assert(WEASEL_IPC_END_MAINTENANCE == 0x800a);
#else
using DeployerMaintenanceClient = weasel::Client;
#endif

#ifndef WEASEL_RUST_DEPLOYER
constexpr int kDictCliUsageError = 2;

bool IsDictCommand(const std::wstring& value, const wchar_t* command) {
  return _wcsicmp(value.c_str(), command) == 0;
}

RimeLeversApi* GetLeversApi() {
  RimeModule* levers = rime_get_api()->find_module("levers");
  if (!levers)
    return nullptr;
  return (RimeLeversApi*)levers->get_api();
}

void PrintDictCliUsage() {
  std::wcerr << L"Usage: WeaselDeployer.exe /dict <command> [arguments]\n"
             << L"Commands:\n"
             << L"  list\n"
             << L"  backup <dict-name>\n"
             << L"  restore <snapshot-file>\n"
             << L"  export <dict-name> <text-file>\n"
             << L"  import <dict-name> <text-file>\n";
}

std::filesystem::path UserDataSyncDir(RimeApi* rime) {
  char dir[MAX_PATH] = {0};
  rime->get_user_data_sync_dir(dir, _countof(dir));
  return std::filesystem::path(u8tow(dir));
}
#endif

}  // namespace

static void CreateFileIfNotExist(std::string filename) {
  std::filesystem::path file_path = WeaselUserDataPath() / u8tow(filename);
  DWORD dwAttrib = GetFileAttributes(file_path.c_str());
  if (!(INVALID_FILE_ATTRIBUTES != dwAttrib &&
        0 == (dwAttrib & FILE_ATTRIBUTE_DIRECTORY))) {
    std::wofstream o(file_path.c_str(), std::ios::app);
    o.close();
  }
}
Configurator::Configurator() {
  CreateFileIfNotExist("default.custom.yaml");
  CreateFileIfNotExist("weasel.custom.yaml");
}

namespace {

template <typename Use>
auto WithDeployerTraits(Use use) {
  RIME_STRUCT(RimeTraits, weasel_traits);
  std::string shared_dir = wtou8(WeaselSharedDataPath().wstring());
  std::string user_dir = wtou8(WeaselUserDataPath().wstring());
  weasel_traits.shared_data_dir = shared_dir.c_str();
  weasel_traits.user_data_dir = user_dir.c_str();
  weasel_traits.prebuilt_data_dir = weasel_traits.shared_data_dir;
  std::string distribution_name = wtou8(get_weasel_ime_name());
  weasel_traits.distribution_name = distribution_name.c_str();
  weasel_traits.distribution_code_name = WEASEL_CODE_NAME;
  weasel_traits.distribution_version = WEASEL_PRODUCT_VERSION;
  weasel_traits.app_name = "rime.weasel";
  std::string log_dir = WeaselLogPath().u8string();
  weasel_traits.log_dir = log_dir.c_str();
  return use(weasel_traits);
}

#ifdef WEASEL_RUST_DEPLOYER
int WriteDeployerLine(void*, int kind, const char* text,
                        size_t size) noexcept {
  try {
    const std::string value(text, size);
    if (kind == 0) {
      std::wcout << u8tow(value) << std::endl;
    } else {
      LOG(ERROR) << value;
    }
    return 1;
  } catch (...) {
    return 0;  // Do not let C++ exceptions unwind into Rust.
  }
}

int RunRustDictionaryCommand(WeaselDeployerAction action, const wchar_t* first,
                             const wchar_t* second) {
  using Action = WeaselDeployerAction;
  return WithDeployerTraits([&](RimeTraits& traits) {
    const WeaselDeployerSettings settings{
        traits.shared_data_dir, traits.user_data_dir, traits.log_dir,
        traits.distribution_name, traits.distribution_code_name,
        traits.distribution_version, traits.app_name};
    if (action == Action::DictionaryList) {
      return weasel_deployer_list_user_dictionaries(
          &settings, nullptr, WriteDeployerLine);
    }
    const auto name_or_path = wtou8(first);
    if (action == Action::DictionaryBackup) {
      return weasel_deployer_backup_user_dictionary(
          &settings, name_or_path.c_str(), nullptr, WriteDeployerLine);
    }
    if (action == Action::DictionaryRestore) {
      return weasel_deployer_transfer_user_dictionary(
          &settings, WeaselDictionaryTransfer::Restore, nullptr,
          name_or_path.c_str(), nullptr, WriteDeployerLine);
    }
    const auto path = wtou8(second);
    const auto operation = action == Action::DictionaryExport
                               ? WeaselDictionaryTransfer::Export
                               : WeaselDictionaryTransfer::Import;
    return weasel_deployer_transfer_user_dictionary(
        &settings, operation, name_or_path.c_str(), path.c_str(), nullptr,
        WriteDeployerLine);
  });
}
#endif

}  // namespace

void Configurator::Initialize() {
  WithDeployerTraits([](RimeTraits& traits) {
    RimeApi* rime_api = rime_get_api();
    assert(rime_api);
    rime_api->setup(&traits);
    LOG(INFO) << "WeaselDeployer reporting.";
    rime_api->deployer_initialize(NULL);
  });
}

static bool configure_switcher(RimeLeversApi* api,
                               RimeSwitcherSettings* switchcer_settings,
                               bool* reconfigured) {
  RimeCustomSettings* settings = (RimeCustomSettings*)switchcer_settings;
  if (!api->load_settings(settings))
    return false;
  SwitcherSettingsDialog dialog(switchcer_settings);
  if (dialog.DoModal() == IDOK) {
    if (api->save_settings(settings))
      *reconfigured = true;
    return true;
  }
  return false;
}

static bool configure_ui(RimeLeversApi* api,
                         UIStyleSettings* ui_style_settings,
                         bool* reconfigured) {
  RimeCustomSettings* settings = ui_style_settings->settings();
  if (!api->load_settings(settings))
    return false;
  UIStyleSettingsDialog dialog(ui_style_settings);
  if (dialog.DoModal() == IDOK) {
    if (api->save_settings(settings))
      *reconfigured = true;
    return true;
  }
  return false;
}

static bool ConfigureWorkspace(bool installing, bool* reconfigured) {
  RimeModule* levers = rime_get_api()->find_module("levers");
  if (!levers)
    return false;
  RimeLeversApi* api = (RimeLeversApi*)levers->get_api();
  if (!api)
    return false;

  std::unique_ptr<RimeCustomSettings, decltype(api->custom_settings_destroy)>
      switcher(reinterpret_cast<RimeCustomSettings*>(
                   api->switcher_settings_init()),
               api->custom_settings_destroy);
  if (!switcher)
    return false;
  UIStyleSettings ui_style_settings;
  if (!ui_style_settings.settings())
    return false;

  bool skip_switcher_settings =
      installing && !api->is_first_run(switcher.get());
  bool skip_ui_style_settings =
      installing && !api->is_first_run(ui_style_settings.settings());

  (skip_switcher_settings ||
   configure_switcher(api, reinterpret_cast<RimeSwitcherSettings*>(switcher.get()),
                      reconfigured)) &&
      (skip_ui_style_settings ||
       configure_ui(api, &ui_style_settings, reconfigured));

  return true;
}

int Configurator::Run(bool installing) {
  bool reconfigured = false;
  if (!ConfigureWorkspace(installing, &reconfigured))
    return 1;
  if (installing || reconfigured) {
    return UpdateWorkspace(reconfigured);
  }
  return 0;
}

#ifdef WEASEL_RUST_DEPLOYER
namespace {

enum class MaintenanceOperation { Deploy, Install, Sync };

class WorkspaceMaintenance {
 public:
  explicit WorkspaceMaintenance(MaintenanceOperation operation)
      : operation_(operation) {}
  WorkspaceMaintenance(const WorkspaceMaintenance&) = delete;
  WorkspaceMaintenance& operator=(const WorkspaceMaintenance&) = delete;

  static int Prepare(void* context) noexcept {
    try {
      return static_cast<WorkspaceMaintenance*>(context)->Prepare();
    } catch (...) {
      return 0;  // No C++ exception may unwind through the Rust caller.
    }
  }

  ~WorkspaceMaintenance() {
    if (!mutex_)
      return;
    CloseHandle(mutex_);  // Release before resuming the Server.
    try {
      if (client_.Connect()) {
        LOG(INFO) << "Resuming service.";
        client_.EndMaintenance();
      }
    } catch (...) {
      // Cleanup must not throw, even if the Server disappears.
    }
  }

 private:
  int Prepare() {
    bool report_errors = false;
    // /install retains the existing first-run dialogs. All their native
    // handles are gone before returning to the headless Rust deployer.
    if (operation_ == MaintenanceOperation::Install &&
        !ConfigureWorkspace(true, &report_errors))
      return 0;
    HANDLE mutex = CreateMutex(NULL, TRUE, L"WeaselDeployerMutex");
    const DWORD status = GetLastError();
    if (!mutex) {
      LOG(ERROR) << "Error creating WeaselDeployerMutex.";
      return 0;
    }
    if (status == ERROR_ALREADY_EXISTS) {
      LOG(WARNING) << "another deployer process is running; aborting operation.";
      CloseHandle(mutex);
      if (operation_ == MaintenanceOperation::Sync) {
        MSG_BY_IDS(IDS_STR_DEPLOYING_WAIT, IDS_STR_WEASEL,
                   MB_OK | MB_ICONINFORMATION);
      } else if (report_errors) {
        MSG_BY_IDS(IDS_STR_DEPLOYING_RESTARTREQ, IDS_STR_WEASEL,
                   MB_OK | MB_ICONINFORMATION);
      }
      return 0;
    }
    mutex_ = mutex;
    if (client_.Connect()) {
      LOG(INFO) << "Turning WeaselServer into maintenance mode.";
      client_.StartMaintenance();
    }
    return 1;
  }

  const MaintenanceOperation operation_;
  HANDLE mutex_ = nullptr;
  DeployerMaintenanceClient client_;
};

int RunRustMaintenance(MaintenanceOperation operation) {
  WorkspaceMaintenance maintenance(operation);
  return WithDeployerTraits([&](RimeTraits& traits) {
    const WeaselDeployerSettings settings{
        traits.shared_data_dir, traits.user_data_dir, traits.log_dir,
        traits.distribution_name, traits.distribution_code_name,
        traits.distribution_version, traits.app_name};
    const auto run = operation == MaintenanceOperation::Sync
                         ? weasel_deployer_sync_user_data
                         : weasel_deployer_update_workspace;
    return run(&settings, &maintenance, WorkspaceMaintenance::Prepare,
               WriteDeployerLine);
  });
}

}  // namespace

int Configurator::RunRustWorkspace(bool installing) {
  return RunRustMaintenance(installing ? MaintenanceOperation::Install
                                       : MaintenanceOperation::Deploy);
}

int Configurator::RunRustSync() {
  return RunRustMaintenance(MaintenanceOperation::Sync);
}
#endif

int Configurator::UpdateWorkspace(bool report_errors) {
  HANDLE hMutex = CreateMutex(NULL, TRUE, L"WeaselDeployerMutex");
  if (!hMutex) {
    LOG(ERROR) << "Error creating WeaselDeployerMutex.";
    return 1;
  }
  if (GetLastError() == ERROR_ALREADY_EXISTS) {
    LOG(WARNING) << "another deployer process is running; aborting operation.";
    CloseHandle(hMutex);
    if (report_errors) {
      // MessageBox(NULL,
      // L"正在執行另一項部署任務，方纔所做的修改將在輸入法再次啓動後生效。",
      // L"【小狼毫】", MB_OK | MB_ICONINFORMATION);
      MSG_BY_IDS(IDS_STR_DEPLOYING_RESTARTREQ, IDS_STR_WEASEL,
                 MB_OK | MB_ICONINFORMATION);
    }
    return 1;
  }

  DeployerMaintenanceClient client;
  if (client.Connect()) {
    LOG(INFO) << "Turning WeaselServer into maintenance mode.";
    client.StartMaintenance();
  }

  {
    RimeApi* rime = rime_get_api();
    // initialize default config, preset schemas
    rime->deploy();
    // initialize weasel config
    rime->deploy_config_file("weasel.yaml", "config_version");
  }

  CloseHandle(hMutex);  // should be closed before resuming service.

  if (client.Connect()) {
    LOG(INFO) << "Resuming service.";
    client.EndMaintenance();
  }
  return 0;
}

int Configurator::DictManagement() {
  HANDLE hMutex = CreateMutex(NULL, TRUE, L"WeaselDeployerMutex");
  if (!hMutex) {
    LOG(ERROR) << "Error creating WeaselDeployerMutex.";
    return 1;
  }
  if (GetLastError() == ERROR_ALREADY_EXISTS) {
    LOG(WARNING) << "another deployer process is running; aborting operation.";
    CloseHandle(hMutex);
    // MessageBox(NULL, L"正在執行另一項部署任務，請稍候再試。", L"【小狼毫】",
    // MB_OK | MB_ICONINFORMATION);
    MSG_BY_IDS(IDS_STR_DEPLOYING_WAIT, IDS_STR_WEASEL,
               MB_OK | MB_ICONINFORMATION);
    return 1;
  }

  DeployerMaintenanceClient client;
  if (client.Connect()) {
    LOG(INFO) << "Turning WeaselServer into maintenance mode.";
    client.StartMaintenance();
  }

  {
    RimeApi* rime = rime_get_api();
    if (RIME_API_AVAILABLE(rime, run_task)) {
      rime->run_task("installation_update");  // setup user data sync dir
    }
    DictManagementDialog dlg;
    dlg.DoModal();
  }

  CloseHandle(hMutex);  // should be closed before resuming service.

  if (client.Connect()) {
    LOG(INFO) << "Resuming service.";
    client.EndMaintenance();
  }
  return 0;
}

#ifdef WEASEL_RUST_DEPLOYER
int Configurator::RunRustDictionary(WeaselDeployerAction action,
                                    const wchar_t* first, const wchar_t* second) {
#else
int Configurator::DictManagement(const std::vector<std::wstring>& args) {
  Initialize();

  if (args.empty()) {
    return DictManagement();
  }

  const std::wstring& command = args.front();
  if (IsDictCommand(command, L"help")) {
    PrintDictCliUsage();
    return args.size() == 1 ? 0 : kDictCliUsageError;
  }

  const bool list = IsDictCommand(command, L"list");
  const bool backup = IsDictCommand(command, L"backup");
  const bool restore = IsDictCommand(command, L"restore");
  const bool export_dict = IsDictCommand(command, L"export");
  const bool import_dict = IsDictCommand(command, L"import");

  const size_t expected_args =
      list ? 1 : (backup || restore ? 2 : (export_dict || import_dict ? 3 : 0));
  if (!expected_args || args.size() != expected_args) {
    PrintDictCliUsage();
    return kDictCliUsageError;
  }
#endif

  HANDLE hMutex = CreateMutex(NULL, TRUE, L"WeaselDeployerMutex");
  if (!hMutex) {
    LOG(ERROR) << "Error creating WeaselDeployerMutex.";
    return 1;
  }
  if (GetLastError() == ERROR_ALREADY_EXISTS) {
    LOG(WARNING) << "another deployer process is running; aborting operation.";
    CloseHandle(hMutex);
    return 1;
  }

  DeployerMaintenanceClient client;
  if (client.Connect()) {
    LOG(INFO) << "Turning WeaselServer into maintenance mode.";
    client.StartMaintenance();
  }

#ifdef WEASEL_RUST_DEPLOYER
  const int result = RunRustDictionaryCommand(action, first, second);
#else
  int result = 0;
  {
    RimeApi* rime = rime_get_api();
    RimeLeversApi* api = GetLeversApi();

    if (!api) {
      LOG(ERROR) << "Rime levers module is unavailable.";
      result = 1;
    } else if (RIME_API_AVAILABLE(rime, run_task)) {
      rime->run_task("installation_update");
    }

    if (!result && list) {
      RimeUserDictIterator iter = {0};
      if (!api->user_dict_iterator_init(&iter)) {
        LOG(ERROR) << "Failed to enumerate user dictionaries.";
        result = 1;
      } else {
        while (const char* dict = api->next_user_dict(&iter)) {
          std::wcout << u8tow(dict) << std::endl;
        }
        api->user_dict_iterator_destroy(&iter);
      }
    } else if (!result && backup) {
      const std::string dict_name = wtou8(args[1]);
      if (!api->backup_user_dict(dict_name.c_str())) {
        LOG(ERROR) << "Failed to backup user dictionary: " << dict_name;
        result = 1;
      } else {
        const std::filesystem::path snapshot =
            UserDataSyncDir(rime) / (args[1] + L".userdb.txt");
        std::wcout << snapshot.wstring() << std::endl;
      }
    } else if (!result && restore) {
      const std::string snapshot = wtou8(args[1]);
      if (!api->restore_user_dict(snapshot.c_str())) {
        LOG(ERROR) << "Failed to restore user dictionary: " << snapshot;
        result = 1;
      }
    } else if (!result && export_dict) {
      const std::string dict_name = wtou8(args[1]);
      const std::string text_file = wtou8(args[2]);
      const int count =
          api->export_user_dict(dict_name.c_str(), text_file.c_str());
      if (count < 0) {
        LOG(ERROR) << "Failed to export user dictionary: " << dict_name;
        result = 1;
      } else {
        std::wcout << count << std::endl;
      }
    } else if (!result && import_dict) {
      const std::string dict_name = wtou8(args[1]);
      const std::string text_file = wtou8(args[2]);
      const int count =
          api->import_user_dict(dict_name.c_str(), text_file.c_str());
      if (count < 0) {
        LOG(ERROR) << "Failed to import user dictionary: " << dict_name;
        result = 1;
      } else {
        std::wcout << count << std::endl;
      }
    }
  }
#endif

  CloseHandle(hMutex);  // should be closed before resuming service.

  if (client.Connect()) {
    LOG(INFO) << "Resuming service.";
    client.EndMaintenance();
  }
  return result;
}

int Configurator::SyncUserData() {
  HANDLE hMutex = CreateMutex(NULL, TRUE, L"WeaselDeployerMutex");
  if (!hMutex) {
    LOG(ERROR) << "Error creating WeaselDeployerMutex.";
    return 1;
  }
  if (GetLastError() == ERROR_ALREADY_EXISTS) {
    LOG(WARNING) << "another deployer process is running; aborting operation.";
    CloseHandle(hMutex);
    // MessageBox(NULL, L"正在執行另一項部署任務，請稍候再試。", L"【小狼毫】",
    // MB_OK | MB_ICONINFORMATION);
    MSG_BY_IDS(IDS_STR_DEPLOYING_WAIT, IDS_STR_WEASEL,
               MB_OK | MB_ICONINFORMATION);
    return 1;
  }

  DeployerMaintenanceClient client;
  if (client.Connect()) {
    LOG(INFO) << "Turning WeaselServer into maintenance mode.";
    client.StartMaintenance();
  }

  {
    RimeApi* rime = rime_get_api();
    if (!rime->sync_user_data()) {
      LOG(ERROR) << "Error synching user data.";
      CloseHandle(hMutex);
      return 1;
    }
    rime->join_maintenance_thread();
  }

  CloseHandle(hMutex);  // should be closed before resuming service.

  if (client.Connect()) {
    LOG(INFO) << "Resuming service.";
    client.EndMaintenance();
  }
  return 0;
}
