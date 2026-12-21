#pragma once

enum class WeaselDeployerAction : int;

class Configurator {
 public:
  explicit Configurator();

  void Initialize();
  int Run(bool installing);
  int UpdateWorkspace(bool report_errors = false);
  int RunRustWorkspace(bool installing);
  int RunRustSync();
  int RunRustDictionary(WeaselDeployerAction action, const wchar_t* first,
                        const wchar_t* second);
  int DictManagement();
};
