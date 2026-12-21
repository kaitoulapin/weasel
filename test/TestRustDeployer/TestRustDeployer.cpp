#include <windows.h>

#include <algorithm>
#include <chrono>
#include <filesystem>
#include <fstream>
#include <iomanip>
#include <iostream>
#include <stdexcept>
#include <string>
#include <vector>

#include <WeaselDeployerRust.h>
#include <rime_api.h>
#include <rime_levers_api.h>

namespace {

struct Listing {
  std::vector<std::string> names;
  std::vector<std::string> diagnostics;
  int code = 0;
};

Listing NativeList(const WeaselDeployerSettings& settings) {
  auto* api = rime_get_api();
  RIME_STRUCT(RimeTraits, traits);
  traits.shared_data_dir = settings.shared_data_dir;
  traits.prebuilt_data_dir = settings.shared_data_dir;
  traits.user_data_dir = settings.user_data_dir;
  traits.app_name = settings.app_name;
  traits.log_dir = settings.log_dir;
  api->setup(&traits);
  api->deployer_initialize(nullptr);
  api->run_task("installation_update");

  Listing listing;
  auto* levers = reinterpret_cast<RimeLeversApi*>(
      api->find_module("levers")->get_api());
  RimeUserDictIterator iter{};
  if (levers->user_dict_iterator_init(&iter)) {
    while (const char* name = levers->next_user_dict(&iter)) {
      listing.names.emplace_back(name);
    }
    levers->user_dict_iterator_destroy(&iter);
  } else {
    listing.code = 1;
    listing.diagnostics.emplace_back("Failed to enumerate user dictionaries.");
  }
  api->finalize();
  return listing;
}

int Record(void* context, int kind, const char* text, size_t size) noexcept {
  try {
    auto& listing = *static_cast<Listing*>(context);
    auto& messages = kind == 0 ? listing.names : listing.diagnostics;
    messages.emplace_back(text, size);
    return 1;
  } catch (...) {
    return 0;
  }
}

bool Compare(const WeaselDeployerSettings& settings, size_t count) {
  const auto old = NativeList(settings);
  Listing now;
  now.code = weasel_deployer_list_user_dictionaries(&settings, &now, Record);
  if (old.code != now.code || old.names != now.names ||
      old.diagnostics != now.diagnostics || now.names.size() != count) {
    std::cerr << "Dictionary listing did not match for " << count
              << " fixture entries.\n";
    return false;
  }
  return true;
}

}  // namespace

namespace {

void IgnoreLog(void*, RimeLogLevel, const char*, int, const char*) {}

int Bench(const std::filesystem::path& source) {
  namespace fs = std::filesystem;
  // Preserve directory entries, not dictionary contents. Never pass the
  // source directory to the commands that update installation metadata.
  const auto root = fs::temp_directory_path() /
                    ("weasel-dict-bench-" + std::to_string(GetCurrentProcessId()) +
                     "-" + std::to_string(GetTickCount64()));
  if (!fs::create_directory(root))
    throw std::runtime_error("cannot create a fresh benchmark directory");
  const auto user = root / "user";
  const auto shared = root / "shared";
  fs::create_directory(user);
  fs::create_directory(shared);
  for (const auto& entry : fs::directory_iterator(source)) {
    const auto dest = user / entry.path().filename();
    if (entry.is_directory()) {
      fs::create_directory(dest);
    } else {
      std::ofstream empty(dest, std::ios::binary);
      if (!empty)
        throw std::runtime_error("cannot mirror benchmark directory entry");
    }
  }
  const auto user_utf8 = user.u8string();
  const auto shared_utf8 = shared.u8string();
  const WeaselDeployerSettings settings{shared_utf8.c_str(), user_utf8.c_str(),
                                        "", "Test", "weasel", "0.0.0", "rime.weasel-bench"};
  RimeSetLogHandler(IgnoreLog, nullptr);
  const auto reference = NativeList(settings);
  if (reference.code != 0 || !Compare(settings, reference.names.size()))
    return 1;

  constexpr int rounds = 11;
  constexpr int repetitions = 180;
  auto measure = [&](bool rust) {
    const auto begin = std::chrono::steady_clock::now();
    for (int i = 0; i < repetitions; ++i) {
      Listing found;
      if (rust) {
        found.code = weasel_deployer_list_user_dictionaries(&settings, &found, Record);
      } else {
        found = NativeList(settings);
      }
      if (found.code != reference.code || found.names != reference.names)
        throw std::runtime_error("listing changed during benchmark");
    }
    return std::chrono::duration<double, std::micro>(
        std::chrono::steady_clock::now() - begin).count() / repetitions;
  };
  measure(false);
  measure(true);
  std::vector<double> old, now, delta;
  for (int i = 0; i < rounds; ++i) {
    if (i % 2 == 0) {
      old.push_back(measure(false));
      now.push_back(measure(true));
    } else {
      now.push_back(measure(true));
      old.push_back(measure(false));
    }
    delta.push_back(now.back() - old.back());
  }
  auto print = [](const char* kind, std::vector<double> values) {
    std::sort(values.begin(), values.end());
    std::cout << kind << " (us per call) min/median/max: " << std::fixed
              << std::setprecision(3) << values.front() << " / "
              << values[values.size() / 2] << " / " << values.back() << '\n';
  };
  std::cout << rounds << " paired rounds x " << repetitions << ", "
            << reference.names.size() << " dictionaries\n";
  print("C++", old);
  print("Rust", now);
  print("paired Rust-C++", delta);
  return 0;
}

}  // namespace

int BackupParity(const std::filesystem::path& input, const std::string& name);
int SeededBackupParity();
int WorkspaceParity();
int SyncParity();
int CliParity();

int wmain(int argc, wchar_t** argv) {
  if (argc == 2 && std::wstring(argv[1]) == L"--cli-parity") {
    try {
      return CliParity();
    } catch (const std::exception& error) {
      std::cerr << error.what() << '\n';
      return 1;
    }
  }
  if (argc == 2 && std::wstring(argv[1]) == L"--sync-parity") {
    try {
      return SyncParity();
    } catch (const std::exception& error) {
      std::cerr << error.what() << '\n';
      return 1;
    }
  }
  if (argc == 2 && std::wstring(argv[1]) == L"--workspace-parity") {
    try {
      return WorkspaceParity();
    } catch (const std::exception& error) {
      std::cerr << error.what() << '\n';
      return 1;
    }
  }
  if (argc == 2 && std::wstring(argv[1]) == L"--backup-fixture") {
    try {
      return SeededBackupParity();
    } catch (const std::exception& error) {
      std::cerr << error.what() << '\n';
      return 1;
    }
  }
  if (argc == 4 && std::wstring(argv[1]) == L"--backup-round-trip") {
    try {
      return BackupParity(argv[2], std::filesystem::path(argv[3]).u8string());
    } catch (const std::exception& error) {
      std::cerr << error.what() << '\n';
      return 1;
    }
  }
  if (argc == 3 && std::wstring(argv[1]) == L"--bench")
    return Bench(argv[2]);
  namespace fs = std::filesystem;
  // Unique, isolated fixture directories. Do not consult the user registry,
  // send IPC, or run any commands against the installed input method.
  const auto root = fs::temp_directory_path() /
                    ("weasel-dict-test-" + std::to_string(GetCurrentProcessId()) +
                     "-" + std::to_string(GetTickCount64()));
  if (!fs::create_directory(root)) {
    std::cerr << "Failed to allocate a fresh fixture directory.\n";
    return 1;
  }

  const auto shared = root / "shared";
  const auto user = root / "user";
  fs::create_directory(shared);
  fs::create_directory(user);
  const auto shared_utf8 = shared.u8string();
  const auto user_utf8 = user.u8string();
  const WeaselDeployerSettings settings{shared_utf8.c_str(), user_utf8.c_str(),
                                        "", "Test", "weasel", "0.0.0", "rime.weasel-test"};
  const bool empty_matches = Compare(settings, 0);
  fs::create_directory(user / "alpha.userdb");
  fs::create_directory(user / L"\u8A5E\u5178.userdb");
  fs::create_directory(user / "not-a-dictionary");
  const bool names_match = Compare(settings, 2);

  Listing invalid;
  invalid.code = weasel_deployer_list_user_dictionaries(nullptr, &invalid, Record);
  const bool invalid_rejected = invalid.code == 1 && invalid.names.empty() &&
                                invalid.diagnostics.size() == 1;
  if (!empty_matches || !names_match || !invalid_rejected)
    return 1;

  std::cout << "Empty and populated dictionary listings match; invalid settings rejected.\n";
  return 0;
}
