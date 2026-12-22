#include <algorithm>
#include <chrono>
#include <cwchar>
#include <initializer_list>
#include <iostream>
#include <stdexcept>
#include <string>
#include <vector>

#include <WeaselDeployerRust.h>

namespace {
using Action = WeaselDeployerAction;

void Check(bool ok, const char* note) {
  if (!ok)
    throw std::runtime_error(note);
}

// Reference the former entry point: it copied argv into a wide-string
// vector before routing, and copied the suffix again for /dict.
Action Legacy(size_t count, const wchar_t* const* arguments) {
  if (count == 0)
    return Action::Configure;
  std::vector<std::wstring> args(arguments, arguments + count);
  const auto matches = [](const std::wstring& text, const wchar_t* option) {
    return _wcsicmp(text.c_str(), option) == 0;
  };
  if (matches(args.front(), L"/dict")) {
    const std::vector<std::wstring> dict(args.begin() + 1, args.end());
    if (dict.empty())
      return Action::DictionaryDialog;
    if (matches(dict.front(), L"help"))
      return dict.size() == 1 ? Action::DictionaryHelp
                              : Action::DictionaryUsageError;
    if (dict.size() == 1 && matches(dict.front(), L"list"))
      return Action::DictionaryList;
    if (dict.size() == 2 && matches(dict.front(), L"backup"))
      return Action::DictionaryBackup;
    if (dict.size() == 2 && matches(dict.front(), L"restore"))
      return Action::DictionaryRestore;
    if (dict.size() == 3 && matches(dict.front(), L"export"))
      return Action::DictionaryExport;
    if (dict.size() == 3 && matches(dict.front(), L"import"))
      return Action::DictionaryImport;
    return Action::DictionaryUsageError;
  }
  if (args.size() != 1)
    return Action::Configure;
  if (matches(args.front(), L"/?") || matches(args.front(), L"/help"))
    return Action::Help;
  if (matches(args.front(), L"/deploy"))
    return Action::Deploy;
  if (matches(args.front(), L"/install"))
    return Action::Install;
  if (matches(args.front(), L"/sync"))
    return Action::Sync;
  return Action::Configure;
}

struct Case {
  std::vector<const wchar_t*> args;
  Action expected;
};

}  // namespace

int CliParity() {
  const Case cases[] = {
      {{}, Action::Configure},
      {{L""}, Action::Configure},
      {{L"/?"}, Action::Help},
      {{L"/HeLP"}, Action::Help},
      {{L"/help", L"extra"}, Action::Configure},
      {{L"/DePLoy"}, Action::Deploy},
      {{L"/deploy", L""}, Action::Configure},
      {{L"/INSTALL"}, Action::Install},
      {{L"/install", L"extra"}, Action::Configure},
      {{L"/SYNC"}, Action::Sync},
      {{L"/sync", L"extra"}, Action::Configure},
      {{L"--deploy"}, Action::Configure},
      {{L"/dict"}, Action::DictionaryDialog},
      {{L"/DICT", L"help"}, Action::DictionaryHelp},
      {{L"/dict", L"help", L"extra"}, Action::DictionaryUsageError},
      {{L"/dict", L"LiSt"}, Action::DictionaryList},
      {{L"/dict", L"lists"}, Action::DictionaryUsageError},
      {{L"/dict", L"list", L""}, Action::DictionaryUsageError},
      {{L"/dict", L""}, Action::DictionaryUsageError},
      {{L"/dict", L"BACKUP", L"\u8a5e\u5eab"}, Action::DictionaryBackup},
      {{L"/dict", L"backup", L""}, Action::DictionaryBackup},
      {{L"/dict", L"restore", L"C:\\\u6587\u4ef6 \u593e\\\u8a5e\u5eab.txt"},
       Action::DictionaryRestore},
      {{L"/dict", L"restore"}, Action::DictionaryUsageError},
      {{L"/dict", L"export", L"\u8a5e\u5eab", L"my file.txt"},
       Action::DictionaryExport},
      {{L"/dict", L"import", L"dict", L"my file.txt"},
       Action::DictionaryImport},
      {{L"/dict", L"import", L"dict"}, Action::DictionaryUsageError},
      {{L"/dict", L"import", L"dict", L"file", L"extra"},
       Action::DictionaryUsageError},
  };

  for (const auto& test : cases) {
    Check(Legacy(test.args.size(), test.args.data()) == test.expected &&
              weasel_deployer_parse_cli(test.args.size(), test.args.data()) ==
                  test.expected,
          "CLI command or arity differs");
  }
  const auto check_help = [](WeaselDeployerHelp kind, const char* expected) {
    Check(std::string(weasel_deployer_help_text(kind)) == expected,
          "CLI help text changed");
  };
  check_help(WeaselDeployerHelp::DictionarySuffix,
             "\n\n/dict list - List user dictionaries\n"
             "/dict backup <dict> - Backup a user dictionary\n"
             "/dict restore <file> - Restore a user dictionary snapshot\n"
             "/dict export <dict> <file> - Export a user dictionary\n"
             "/dict import <dict> <file> - Import a user dictionary");
  check_help(WeaselDeployerHelp::Fallback,
             "Usage: WeaselDeployer.exe [options]\n"
             "/? or /help\t\t- Show this help message\n"
             "/deploy\t\t- Update Workspace\n"
             "/dict\t\t- Manage dictionary\n"
             "/dict list\t\t- List user dictionaries\n"
             "/dict backup <dict>\t- Backup a user dictionary\n"
             "/dict restore <file>\t- Restore a user dictionary snapshot\n"
             "/dict export <dict> <file>\t- Export a user dictionary\n"
             "/dict import <dict> <file>\t- Import a user dictionary\n"
             "/sync\t\t- Sync user data\n"
             "/install\t\t- Install Weasel (Initial deployment)");
  check_help(WeaselDeployerHelp::DictionaryUsage,
             "Usage: WeaselDeployer.exe /dict <command> [arguments]\n"
             "Commands:\n"
             "  list\n"
             "  backup <dict-name>\n"
             "  restore <snapshot-file>\n"
             "  export <dict-name> <text-file>\n"
             "  import <dict-name> <text-file>\n");

  const auto time = [&](auto parse) {
    const auto start = std::chrono::steady_clock::now();
    int checksum = 0;
    for (int repeat = 0; repeat < 10000; ++repeat) {
      for (const auto& test : cases)
        checksum += static_cast<int>(parse(test.args.size(), test.args.data()));
    }
    const auto elapsed = std::chrono::steady_clock::now() - start;
    int expected = 0;
    for (const auto& test : cases)
      expected += static_cast<int>(test.expected);
    Check(checksum == expected * 10000, "benchmark command selection differs");
    return std::chrono::duration<double, std::nano>(elapsed).count() /
           (10000 * std::size(cases));
  };
  std::vector<double> old, modern;
  for (int round = 0; round < 7; ++round) {
    if (round % 2 == 0) {
      old.push_back(time(Legacy));
      modern.push_back(time(weasel_deployer_parse_cli));
    } else {
      modern.push_back(time(weasel_deployer_parse_cli));
      old.push_back(time(Legacy));
    }
  }
  std::sort(old.begin(), old.end());
  std::sort(modern.begin(), modern.end());
  std::cout << std::size(cases)
            << " CLI routes and all three help strings match.\n"
            << "Routing median (ns/command): legacy " << old[3] << ", Rust "
            << modern[3] << '\n';
  return 0;
}
