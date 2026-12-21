#include "stdafx.h"
#include "WeaselDeployer.h"
#include "Configurator.h"
#include "SwitcherSettingsDialog.h"
#include "UIStyleSettings.h"
#include "UIStyleSettingsDialog.h"
#include "DictManagementDialog.h"
#include <WeaselConstants.h>
#include <WeaselDeployerRust.h>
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
#include <string>

namespace {

// Share the maintenance scope with the standalone CLI.
class DeployerMaintenance {
 public:
  enum class State { Error = -1, Busy = 0, Acquired = 1 };

  State Acquire() {
    const auto name = weasel::GetPipeName();
    int status = -1;
    guard_.reset(
        weasel_deployer_maintenance_acquire(name.data(), name.size(), &status));
    return static_cast<State>(status);
  }

  void Begin() {
    weasel_deployer_maintenance_begin(guard_.get());
  }

  void Finish() noexcept {
    guard_.reset();
  }

  ~DeployerMaintenance() { Finish(); }

 private:
  std::unique_ptr<WeaselMaintenance, decltype(&weasel_deployer_maintenance_close)>
      guard_{nullptr, weasel_deployer_maintenance_close};
};

static_assert(sizeof(weasel::PipeMessage) == 12);
static_assert(WEASEL_IPC_START_MAINTENANCE == 0x8009);
static_assert(WEASEL_IPC_END_MAINTENANCE == 0x800a);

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

 private:
  int Prepare() {
    bool report_errors = false;
    // /install retains the existing first-run dialogs. All their native
    // handles are gone before returning to the headless Rust deployer.
    if (operation_ == MaintenanceOperation::Install &&
        !ConfigureWorkspace(true, &report_errors))
      return 0;
    const auto status = maintenance_.Acquire();
    if (status == DeployerMaintenance::State::Error) {
      LOG(ERROR) << "Error creating WeaselDeployerMutex.";
      return 0;
    }
    if (status == DeployerMaintenance::State::Busy) {
      LOG(WARNING) << "another deployer process is running; aborting operation.";
      if (operation_ == MaintenanceOperation::Sync) {
        MSG_BY_IDS(IDS_STR_DEPLOYING_WAIT, IDS_STR_WEASEL,
                   MB_OK | MB_ICONINFORMATION);
      } else if (report_errors) {
        MSG_BY_IDS(IDS_STR_DEPLOYING_RESTARTREQ, IDS_STR_WEASEL,
                   MB_OK | MB_ICONINFORMATION);
      }
      return 0;
    }
    maintenance_.Begin();
    return 1;
  }

  const MaintenanceOperation operation_;
  DeployerMaintenance maintenance_;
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

int Configurator::UpdateWorkspace(bool report_errors) {
  DeployerMaintenance maintenance;
  const auto status = maintenance.Acquire();
  if (status == DeployerMaintenance::State::Error) {
    LOG(ERROR) << "Error creating WeaselDeployerMutex.";
    return 1;
  }
  if (status == DeployerMaintenance::State::Busy) {
    LOG(WARNING) << "another deployer process is running; aborting operation.";
    if (report_errors) {
      // MessageBox(NULL,
      // L"正在執行另一項部署任務，方纔所做的修改將在輸入法再次啓動後生效。",
      // L"【小狼毫】", MB_OK | MB_ICONINFORMATION);
      MSG_BY_IDS(IDS_STR_DEPLOYING_RESTARTREQ, IDS_STR_WEASEL,
                 MB_OK | MB_ICONINFORMATION);
    }
    return 1;
  }

  maintenance.Begin();

  {
    RimeApi* rime = rime_get_api();
    // initialize default config, preset schemas
    rime->deploy();
    // initialize weasel config
    rime->deploy_config_file("weasel.yaml", "config_version");
  }

  maintenance.Finish();
  return 0;
}

int Configurator::DictManagement() {
  DeployerMaintenance maintenance;
  const auto status = maintenance.Acquire();
  if (status == DeployerMaintenance::State::Error) {
    LOG(ERROR) << "Error creating WeaselDeployerMutex.";
    return 1;
  }
  if (status == DeployerMaintenance::State::Busy) {
    LOG(WARNING) << "another deployer process is running; aborting operation.";
    // MessageBox(NULL, L"正在執行另一項部署任務，請稍候再試。", L"【小狼毫】",
    // MB_OK | MB_ICONINFORMATION);
    MSG_BY_IDS(IDS_STR_DEPLOYING_WAIT, IDS_STR_WEASEL,
               MB_OK | MB_ICONINFORMATION);
    return 1;
  }

  maintenance.Begin();

  {
    RimeApi* rime = rime_get_api();
    if (RIME_API_AVAILABLE(rime, run_task)) {
      rime->run_task("installation_update");  // setup user data sync dir
    }
    DictManagementDialog dlg;
    dlg.DoModal();
  }

  maintenance.Finish();
  return 0;
}

int Configurator::RunRustDictionary(WeaselDeployerAction action,
                                    const wchar_t* first, const wchar_t* second) {

  DeployerMaintenance maintenance;
  const auto status = maintenance.Acquire();
  if (status == DeployerMaintenance::State::Error) {
    LOG(ERROR) << "Error creating WeaselDeployerMutex.";
    return 1;
  }
  if (status == DeployerMaintenance::State::Busy) {
    LOG(WARNING) << "another deployer process is running; aborting operation.";
    return 1;
  }

  maintenance.Begin();

  const int result = RunRustDictionaryCommand(action, first, second);

  maintenance.Finish();
  return result;
}
