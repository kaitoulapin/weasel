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
    return {shared_text.c_str(),
            user_text.c_str(),
            "",
            "Test",
            "weasel",
            "0.0.0",
            "rime.weasel-backup-test"};
  }

  fs::path Snapshot(const std::string& name) const {
    return sync / "weasel-backup-test" / fs::u8path(name + ".userdb.txt");
  }
};

class Native {
 public:
  explicit Native(const Profile& profile, bool load_installation = true)
      : api_(rime_get_api()) {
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
    levers =
        module ? reinterpret_cast<RimeLeversApi*>(module->get_api()) : nullptr;
    if (!levers ||
        (load_installation && !api_->run_task("installation_update"))) {
      api_->finalize();
      throw std::runtime_error("native test deployer initialization failed");
    }
  }
  ~Native() { api_->finalize(); }
  Native(const Native&) = delete;
  Native& operator=(const Native&) = delete;
  bool Sync() {
    if (!api_->sync_user_data())
      return false;
    api_->join_maintenance_thread();
    return true;
  }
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
  Check(native.levers->backup_user_dict(name.c_str()) != 0,
        "native backup failed");
}

void RustBackup(const Profile& profile, const std::string& name) {
  const auto settings = profile.Settings();
  Output output;
  Check(weasel_deployer_backup_user_dictionary(&settings, name.c_str(), &output,
                                               Capture) == 0,
        "Rust backup failed");
  Check(!output.error && fs::u8path(output.line) == profile.Snapshot(name),
        "Rust output did not name the expected isolated snapshot");
}

int Export(const Profile& profile,
           const std::string& name,
           const fs::path& path) {
  Native native(profile);
  return native.levers->export_user_dict(name.c_str(), path.u8string().c_str());
}

void NativeRestore(const Profile& profile, const fs::path& snapshot) {
  Native native(profile);
  Check(native.levers->restore_user_dict(snapshot.u8string().c_str()) != 0,
        "legacy restore failed");
}

int NativeImport(const Profile& profile,
                 const std::string& name,
                 const fs::path& path) {
  Native native(profile);
  return native.levers->import_user_dict(name.c_str(), path.u8string().c_str());
}

void RustTransfer(const Profile& profile,
                  WeaselDictionaryTransfer operation,
                  const std::string& name,
                  const fs::path& file,
                  const std::string& expected_output) {
  const auto settings = profile.Settings();
  Output output;
  Check(weasel_deployer_transfer_user_dictionary(
            &settings, operation, name.c_str(), file.u8string().c_str(),
            &output, Capture) == 0,
        "Rust dictionary transfer failed");
  Check(!output.error && output.line == expected_output,
        "Rust dictionary transfer stdout differs");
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
             std::chrono::steady_clock::now() - start)
      .count();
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
  const auto root =
      fs::temp_directory_path() /
      ("weasel-backup-parity-" + std::to_string(GetCurrentProcessId()) + "-" +
       std::to_string(GetTickCount64()));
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
  Check(expected.size() == static_cast<size_t>(rows),
        "source export count mismatch");

  struct PairedTimes {
    const char* label;
    std::vector<double> native, rust, deltas;
    void Add(double a, double b) {
      native.push_back(a);
      rust.push_back(b);
      deltas.push_back(b - a);
    }
    void Print() const {
      std::cout << label << " (ms median): C++ " << Median(native) << ", Rust "
                << Median(rust) << ", paired Rust-C++ " << Median(deltas)
                << '\n';
    }
  };
  PairedTimes backup_times{"backup"}, restore_times{"restore"};
  PairedTimes export_times{"export"}, import_times{"import"};
  constexpr int repeats = 9;
  for (int round = 0; round < repeats; ++round) {
    const Profile old(root / ("old-" + std::to_string(round)));
    const Profile modern(root / ("rust-" + std::to_string(round)));
    fs::copy(input, old.user / relative_db, fs::copy_options::recursive);
    fs::copy(input, modern.user / relative_db, fs::copy_options::recursive);
    const auto pair = [&](PairedTimes& times, auto native, auto rust) {
      double a, b;
      if (round % 2 == 0) {
        a = Milliseconds(native);
        b = Milliseconds(rust);
      } else {
        b = Milliseconds(rust);
        a = Milliseconds(native);
      }
      times.Add(a, b);
    };
    pair(
        backup_times, [&] { NativeBackup(old, name); },
        [&] { RustBackup(modern, name); });
    Check(Rows(old.Snapshot(name)) == Rows(modern.Snapshot(name)),
          "native and Rust snapshot data differ");

    const Profile restored_old(root /
                               ("restored-old-" + std::to_string(round)));
    const Profile restored_rust(root /
                                ("restored-rust-" + std::to_string(round)));
    // Cross the producers: each implementation restores the other one's
    // snapshot, and neither may use the source profile's sync configuration.
    pair(
        restore_times,
        [&] { NativeRestore(restored_old, modern.Snapshot(name)); },
        [&] {
          RustTransfer(restored_rust, WeaselDictionaryTransfer::Restore, "",
                       old.Snapshot(name), "");
        });

    const auto old_export =
        root / ("restored-old-" + std::to_string(round) + ".tsv");
    const auto rust_export =
        root / ("restored-rust-" + std::to_string(round) + ".tsv");
    const auto count_text = std::to_string(rows);
    pair(
        export_times,
        [&] {
          Check(Export(restored_old, name, old_export) == rows,
                "native export count differs");
        },
        [&] {
          RustTransfer(restored_rust, WeaselDictionaryTransfer::Export, name,
                       rust_export, count_text);
        });
    Check(Rows(old_export) == expected && Rows(rust_export) == expected,
          "restored data differs from original export");

    const Profile imported_old(root /
                               ("imported-old-" + std::to_string(round)));
    const Profile imported_rust(root /
                                ("imported-rust-" + std::to_string(round)));
    pair(
        import_times,
        [&] {
          Check(NativeImport(imported_old, name, rust_export) == rows,
                "native import count differs");
        },
        [&] {
          RustTransfer(imported_rust, WeaselDictionaryTransfer::Import, name,
                       old_export, count_text);
        });
    if (round == 0) {
      const auto old_again = root / "imported-old.tsv";
      const auto rust_again = root / "imported-rust.tsv";
      Check(Export(imported_old, name, old_again) == rows &&
                Export(imported_rust, name, rust_again) == rows &&
                Rows(old_again) == expected && Rows(rust_again) == expected,
            "cross-import changed entries or commit counts");

      const Profile empty(root / "empty-transfer");
      const auto empty_file = root / "empty.tsv";
      std::ofstream(empty_file).close();
      RustTransfer(empty, WeaselDictionaryTransfer::Import, "empty", empty_file,
                   "0");
      RustTransfer(empty, WeaselDictionaryTransfer::Export, "empty",
                   root / "empty-export.tsv", "0");

      const auto negative = [&](WeaselDictionaryTransfer operation,
                                const char* dict, const fs::path& path) {
        const auto empty_settings = empty.Settings();
        Output fail;
        Check(weasel_deployer_transfer_user_dictionary(
                  &empty_settings, operation, dict, path.u8string().c_str(),
                  &fail, Capture) == 1 &&
                  fail.line.empty() && fail.error,
              "failed transfer must return 1 and print no success output");
      };
      negative(WeaselDictionaryTransfer::Restore, "",
               root / "missing.userdb.txt");
      negative(WeaselDictionaryTransfer::Export, "missing",
               root / "missing-export.tsv");
      negative(WeaselDictionaryTransfer::Import, "", empty_file);

      const auto settings = modern.Settings();
      Output missing;
      Check(weasel_deployer_backup_user_dictionary(
                &settings, "weasel-backup-missing", &missing, Capture) == 1 &&
                missing.error && missing.line.empty(),
            "missing dictionary must fail without a snapshot path");
    }
  }
  std::cout << "Cross-restored, exported and reimported " << rows
            << " entries. Payloads, CLI outputs and exit statuses match.\n"
            << repeats << " paired runs per operation:\n"
            << std::fixed << std::setprecision(3);
  backup_times.Print();
  restore_times.Print();
  export_times.Print();
  import_times.Print();
  return 0;
}

int SeededBackupParity() {
  RimeSetLogHandler(IgnoreBackupLog, nullptr);
  const auto root =
      fs::temp_directory_path() /
      ("weasel-backup-seed-" + std::to_string(GetCurrentProcessId()) + "-" +
       std::to_string(GetTickCount64()));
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
    Check(native.levers->import_user_dict("seed", tsv.u8string().c_str()) ==
              20000,
          "native seed import failed");
  }
  // The source and destination installation IDs differ intentionally, so both
  // backups exercise librime's metadata recreation in disposable DBs.
  return BackupParity(profile.user / "seed.userdb", "seed");
}

int SyncParity() {
  RimeSetLogHandler(IgnoreBackupLog, nullptr);
  const auto root =
      fs::temp_directory_path() /
      ("weasel-sync-parity-" + std::to_string(GetCurrentProcessId()) + "-" +
       std::to_string(GetTickCount64()));
  Check(fs::create_directory(root), "sync fixture root already exists");

  constexpr auto name = "weasel-sync-test";
  const auto local_table = root / "local.tsv";
  const auto peer_table = root / "peer.tsv";
  {
    std::ofstream local(local_table);
    for (int i = 0; i < 20000; ++i)
      local << "local" << i << "\tk" << i << "\t" << (i % 100 + 1) << '\n';
    std::ofstream peer(peer_table);
    for (int i = 0; i < 100; ++i)
      peer << "peer" << i << "\tp" << i << "\t" << (i + 1) << '\n';
    Check(local.good() && peer.good(), "failed to write sync input tables");
  }
  const Profile local(root / "local");
  const Profile peer(root / "peer");
  Check(NativeImport(local, name, local_table) == 20000 &&
            NativeImport(peer, name, peer_table) == 100,
        "failed to seed sync profiles");
  NativeBackup(peer, name);

  struct Host {
    Output output;
    int prepared = 0;
    bool allow = true;
  };
  const auto prepare = +[](void* context) noexcept {
    auto& host = *static_cast<Host*>(context);
    ++host.prepared;
    return host.allow && rime_get_api()->find_module("levers") ? 1 : 0;
  };
  const auto write = +[](void* context, int kind, const char* text,
                         size_t length) noexcept {
    return Capture(&static_cast<Host*>(context)->output, kind, text, length);
  };
  const auto run = [&](const Profile& profile, Host& host) {
    const auto settings = profile.Settings();
    return weasel_deployer_sync_user_data(&settings, &host, prepare, write);
  };

  const Profile rejected(root / "rejected");
  Host veto;
  veto.allow = false;
  Check(run(rejected, veto) == 1 && veto.prepared == 1 && veto.output.error &&
            veto.output.line.empty() && !fs::exists(rejected.sync),
        "maintenance veto ran synchronization");
  Check(weasel_deployer_sync_user_data(nullptr, nullptr, nullptr, nullptr) == 1,
        "missing maintenance callback was accepted");

  constexpr int rounds = 9;
  std::vector<double> native_times, rust_times, deltas;
  for (int round = 0; round < rounds; ++round) {
    const Profile old(root / ("native-" + std::to_string(round)));
    const Profile modern(root / ("rust-" + std::to_string(round)));
    for (const auto* profile : {&old, &modern}) {
      fs::copy(local.user / (std::string(name) + ".userdb"),
               profile->user / (std::string(name) + ".userdb"),
               fs::copy_options::recursive);
      std::ofstream installation(profile->user / "installation.yaml",
                                 std::ios::app);
      installation << "backup_config_files: true\n";
      std::ofstream config(profile->user / "weasel.custom.yaml");
      config << "patch: {}\n";
      Check(installation.good() && config.good(), "failed to seed sync config");
      const auto peer_dir = profile->sync / "peer";
      fs::create_directories(peer_dir);
      fs::copy_file(peer.Snapshot(name),
                    peer_dir / (std::string(name) + ".userdb.txt"));
    }
    Host host;
    const auto native = [&] {
      Native runtime(old, false);
      Check(runtime.Sync(), "native sync was rejected");
    };
    const auto rust = [&] {
      Check(run(modern, host) == 0, "Rust sync was rejected");
    };
    double a, b;
    if (round % 2 == 0) {
      a = Milliseconds(native);
      b = Milliseconds(rust);
    } else {
      b = Milliseconds(rust);
      a = Milliseconds(native);
    }
    native_times.push_back(a);
    rust_times.push_back(b);
    deltas.push_back(b - a);

    Check(host.prepared == 1 && !host.output.error && host.output.line.empty(),
          "sync preparation or stdout changed");
    const auto config = "weasel-backup-test/weasel.custom.yaml";
    Check(Rows(old.sync / config) == std::vector<std::string>{"patch: {}"} &&
              Rows(modern.sync / config) == Rows(old.sync / config),
          "configuration backup differs");
    const auto snapshot = Rows(modern.Snapshot(name));
    Check(snapshot.size() == 20100 && snapshot == Rows(old.Snapshot(name)),
          "sync snapshots differ or lost rows");
    const auto old_tsv = old.user / "result.tsv";
    const auto new_tsv = modern.user / "result.tsv";
    Check(Export(old, name, old_tsv) == 20100 &&
              Export(modern, name, new_tsv) == 20100 &&
              Rows(old_tsv) == Rows(new_tsv),
          "peer and local entries were not merged identically");
  }
  const Profile old_failed(root / "native-worker-error");
  const Profile rust_failed(root / "rust-worker-error");
  for (const auto* profile : {&old_failed, &rust_failed}) {
    // A regular file at sync_dir makes the native worker fail to write its
    // backups; the async API nevertheless reports that it accepted the work.
    std::ofstream blocked(profile->sync);
    blocked << "not a directory\n";
    Check(blocked.good(), "failed to seed blocked sync directory");
    fs::copy(local.user / (std::string(name) + ".userdb"),
             profile->user / (std::string(name) + ".userdb"),
             fs::copy_options::recursive);
  }
  bool native_accepted;
  {
    Native runtime(old_failed, false);
    native_accepted = runtime.Sync();
  }
  Host failed_host;
  Check(run(rust_failed, failed_host) == (native_accepted ? 0 : 1) &&
            failed_host.prepared == 1 && fs::is_regular_file(rust_failed.sync),
        "worker failure changed native exit semantics");

  std::cout
      << "Synced 20,000 local + 100 peer entries in " << rounds
      << " paired runs; snapshots, exports, veto and worker status match.\n"
      << std::fixed << std::setprecision(3) << "sync (ms median): C++ "
      << Median(native_times) << ", Rust " << Median(rust_times)
      << ", paired Rust-C++ " << Median(deltas) << '\n';
  return 0;
}
