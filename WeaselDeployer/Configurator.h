#pragma once

#include <string>
#include <vector>

class UIStyleSettings;
#ifdef WEASEL_RUST_DEPLOYER
enum class WeaselDeployerAction : int;
#endif

class Configurator {
 public:
  explicit Configurator();

  void Initialize();
  int Run(bool installing);
  int UpdateWorkspace(bool report_errors = false);
#ifdef WEASEL_RUST_DEPLOYER
  int RunRustWorkspace(bool installing);
  int RunRustSync();
  int RunRustDictionary(WeaselDeployerAction action, const wchar_t* first,
                        const wchar_t* second);
#else
  int DictManagement(const std::vector<std::wstring>& args);
#endif
  int DictManagement();
  int SyncUserData();
};
