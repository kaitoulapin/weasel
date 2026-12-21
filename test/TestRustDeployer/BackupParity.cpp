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

namespace fs = std::filesystem;

void Check(bool ok, const char* failure) {
  if (!ok)
    throw std::runtime_error(failure);
}

void IgnoreBackupLog(void*, RimeLogLevel, const char*, int, const char*) {}

// Profiles are created from scratch; never inherit a production
// installation.yaml or its sync_dir, even if the source DB is real.
struct Profile {
  fs::path user, shared, sync;
  std::string user_text, shared_text;

  explicit Profile(const fs::path& base)
      : user(base / "user"),
        shared(base / "shared"),
        sync(base / "sync"),
        user_text(user.u8string()),
        shared_text(shared.u8string()) {
    fs::create_directories(user);
    fs::create_directories(shared);
    std::ofstream info(user / "installation.yaml");
    info << "installation_id: weasel-backup-test\n"
         << "sync_dir: '" << sync.generic_u8string() << "'\n";
    Check(info.good(), "could not write isolated installation metadata");
  }

  WeaselDeployerSettings Settings() const {
    return {shared_text.c_str(), user_text.c_str(), "", "Test",
            "weasel", "0.0.0", "rime.weasel-backup-test"};
  }

  fs::path Snapshot(const std::string& name) const {
    return sync / "weasel-backup-test" / fs::u8path(name + ".userdb.txt");
  }
};

class Native {
 public:
  explicit Native(const Profile& profile) : api_(rime_get_api()) {
    const auto settings = profile.Settings();
    RIME_STRUCT(RimeTraits, traits);
    traits.shared_data_dir = settings.shared_data_dir;
    traits.prebuilt_data_dir = settings.shared_data_dir;
    traits.user_data_dir = settings.user_data_dir;
    traits.log_dir = settings.log_dir;
    traits.distribution_name = settings.distribution_name;
    traits.distribution_code_name = settings.distribution_code_name;
    traits.distribution_version = settings.distribution_version;
    traits.app_name = settings.app_name;
    api_->setup(&traits);
    api_->deployer_initialize(nullptr);
    RimeModule* module = api_->find_module("levers");
    levers = module ? reinterpret_cast<RimeLeversApi*>(module->get_api()) : nullptr;
    if (!levers || !api_->run_task("installation_update")) {
      api_->finalize();
      throw std::runtime_error("native test deployer initialization failed");
    }
  }
  ~Native() { api_->finalize(); }
  Native(const Native&) = delete;
  Native& operator=(const Native&) = delete;
  RimeLeversApi* levers;

 private:
  RimeApi* api_;
};

struct Output {
  std::string line;
  bool error = false;
};

int Capture(void* context, int kind, const char* text, size_t length) noexcept {
  try {
    auto& output = *static_cast<Output*>(context);
    if (kind)
      output.error = true;
    else
      output.line.assign(text, length);
    return 1;
  } catch (...) {
    return 0;
  }
}

void NativeBackup(const Profile& profile, const std::string& name) {
  Native native(profile);
  Check(native.levers->backup_user_dict(name.c_str()) != 0, "native backup failed");
}

void RustBackup(const Profile& profile, const std::string& name) {
  const auto settings = profile.Settings();
  Output output;
  Check(weasel_deployer_backup_user_dictionary(
            &settings, name.c_str(), &output, Capture) == 0,
        "Rust backup failed");
  Check(!output.error && fs::u8path(output.line) == profile.Snapshot(name),
        "Rust output did not name the expected isolated snapshot");
}

int Export(const Profile& profile, const std::string& name, const fs::path& path) {
  Native native(profile);
  return native.levers->export_user_dict(name.c_str(), path.u8string().c_str());
}

int RestoreAndExport(const Profile& profile, const std::string& name,
                     const fs::path& snapshot, const fs::path& destination) {
  Native native(profile);
  Check(native.levers->restore_user_dict(snapshot.u8string().c_str()) != 0,
        "legacy restore failed");
  return native.levers->export_user_dict(name.c_str(), destination.u8string().c_str());
}

std::vector<std::string> Rows(const fs::path& file) {
  std::ifstream input(file);
  Check(input.good(), "expected snapshot/export does not exist");
  std::vector<std::string> rows;
  std::string line;
  while (std::getline(input, line)) {
    if (!line.empty() && line[0] != '#')
      rows.push_back(line);
  }
  std::sort(rows.begin(), rows.end());
  return rows;
}

template <class Run>
double Milliseconds(Run run) {
  const auto start = std::chrono::steady_clock::now();
  run();
  return std::chrono::duration<double, std::milli>(
             std::chrono::steady_clock::now() - start).count();
}

double Median(std::vector<double> values) {
  std::sort(values.begin(), values.end());
  return values[values.size() / 2];
}

}  // namespace

int BackupParity(const fs::path& input, const std::string& name) {
  // This mode takes an already stable, isolated copy. The PowerShell test
  // driver checks for reparse points and copies no installation settings.
  RimeSetLogHandler(IgnoreBackupLog, nullptr);
  const auto root = fs::temp_directory_path() /
                    ("weasel-backup-parity-" + std::to_string(GetCurrentProcessId()) +
                     "-" + std::to_string(GetTickCount64()));
  Check(fs::create_directory(root), "test root already exists");
  Check(!name.empty() && name.find_first_of("/\\:") == std::string::npos,
        "invalid dictionary name in test");
  const auto relative_db = fs::u8path(name + ".userdb");

  const Profile baseline(root / "baseline");
  fs::copy(input, baseline.user / relative_db, fs::copy_options::recursive);
  const auto baseline_export = root / "initial.tsv";
  const int rows = Export(baseline, name, baseline_export);
  Check(rows > 0, "source copy could not be exported");
  const auto expected = Rows(baseline_export);
  Check(expected.size() == static_cast<size_t>(rows), "source export count mismatch");

  std::vector<double> old_times, new_times, deltas;
  constexpr int repeats = 9;
  for (int round = 0; round < repeats; ++round) {
    const Profile old(root / ("old-" + std::to_string(round)));
    const Profile modern(root / ("rust-" + std::to_string(round)));
    fs::copy(input, old.user / relative_db, fs::copy_options::recursive);
    fs::copy(input, modern.user / relative_db, fs::copy_options::recursive);
    double a, b;
    if (round % 2 == 0) {
      a = Milliseconds([&] { NativeBackup(old, name); });
      b = Milliseconds([&] { RustBackup(modern, name); });
    } else {
      b = Milliseconds([&] { RustBackup(modern, name); });
      a = Milliseconds([&] { NativeBackup(old, name); });
    }
    old_times.push_back(a);
    new_times.push_back(b);
    deltas.push_back(b - a);

    Check(Rows(old.Snapshot(name)) == Rows(modern.Snapshot(name)),
          "native and Rust snapshot data differ");
    if (round == 0) {
      const Profile restored_old(root / "restored-old");
      const Profile restored_rust(root / "restored-rust");
      const auto old_export = root / "restored-old.tsv";
      const auto rust_export = root / "restored-rust.tsv";
      Check(RestoreAndExport(restored_old, name, old.Snapshot(name), old_export) == rows &&
                RestoreAndExport(restored_rust, name, modern.Snapshot(name), rust_export) == rows &&
                Rows(old_export) == expected && Rows(rust_export) == expected,
            "restored data differs from original export");

      const Profile imported(root / "reimported");
      {
        Native native(imported);
        Check(native.levers->import_user_dict(name.c_str(), rust_export.u8string().c_str()) == rows,
              "legacy reimport count differs");
      }
      const auto reexport = root / "reimported.tsv";
      Check(Export(imported, name, reexport) == rows && Rows(reexport) == expected,
            "legacy reimport changed row contents");

      const auto settings = modern.Settings();
      Output missing;
      Check(weasel_deployer_backup_user_dictionary(
                &settings, "weasel-backup-missing", &missing, Capture) == 1 &&
                missing.error && missing.line.empty(),
            "missing dictionary must fail without a snapshot path");
    }
  }
  std::cout << "Backed up, restored, exported and reimported " << rows
            << " entries. Payloads match.\n";
  std::cout << std::fixed << std::setprecision(3)
            << repeats << " paired backups (ms median): C++ " << Median(old_times)
            << ", Rust " << Median(new_times)
            << ", paired Rust-C++ " << Median(deltas) << "\n";
  return 0;
}

int SeededBackupParity() {
  RimeSetLogHandler(IgnoreBackupLog, nullptr);
  const auto root = fs::temp_directory_path() /
                    ("weasel-backup-seed-" + std::to_string(GetCurrentProcessId()) +
                     "-" + std::to_string(GetTickCount64()));
  Check(fs::create_directory(root), "test root already exists");
  const Profile profile(root / "seed");
  {
    std::ofstream installation(profile.user / "installation.yaml");
    installation << "installation_id: seed-source\n"
                 << "sync_dir: '" << profile.sync.generic_u8string() << "'\n";
    Check(installation.good(), "could not write seed metadata");
  }

  const auto tsv = root / "seed.tsv";
  {
    std::ofstream seed(tsv);
    for (int i = 0; i < 20000; ++i)
      seed << "\xe8\xa9\x9e" << i << '\t' << "test" << i << '\t'
           << (i % 100 + 1) << '\n';
    Check(seed.good(), "could not write seed export");
  }
  {
    Native native(profile);
    Check(native.levers->import_user_dict("seed", tsv.u8string().c_str()) == 20000,
          "native seed import failed");
  }
  // The source and destination installation IDs differ intentionally, so both
  // backups exercise librime's metadata recreation in disposable DBs.
  return BackupParity(profile.user / "seed.userdb", "seed");
}
