#include <windows.h>

#include <algorithm>
#include <chrono>
#include <filesystem>
#include <fstream>
#include <iomanip>
#include <iostream>
#include <iterator>
#include <stdexcept>
#include <string>
#include <vector>

#include <WeaselDeployerRust.h>
#include <rime_api.h>

namespace {

namespace fs = std::filesystem;

constexpr const char* kDefault =
    "config_version: '1.0'\nschema_list:\n  - schema: test\n";
constexpr const char* kSchema =
    "schema:\n  schema_id: test\n  name: Test\n  version: '1.0'\n"
    "engine:\n  processors: [speller, selector, express_editor]\n"
    "  segmentors: [abc_segmentor, fallback_segmentor]\n"
    "  translators: [table_translator]\n"
    "speller:\n  alphabet: abcdefghijklmnopqrstuvwxyz\n"
    "translator:\n  dictionary: test\n";

void Assert(bool condition, const char* note) {
  if (!condition)
    throw std::runtime_error(note);
}

void Write(const fs::path& path, const std::string& content) {
  std::ofstream out(path, std::ios::binary);
  out << content;
  Assert(out.good(), "workspace test fixture write failed");
}

std::string Read(const fs::path& path) {
  std::ifstream in(path, std::ios::binary);
  Assert(in.good(), "workspace build artifact missing");
  return {std::istreambuf_iterator<char>(in), std::istreambuf_iterator<char>()};
}

void Quiet(void*, RimeLogLevel, const char*, int, const char*) {}

struct Host {
  fs::path user;
  bool install = false;
  bool allow = true;
  int prepare_calls = 0;
  int lines_printed = 0;
};

// Simulates the native install UI saving a setting after Rime has loaded
// levers, before the workspace is deployed. No dialog or IPC is used in tests.
int Prepare(void* ptr) noexcept {
  try {
    auto& host = *static_cast<Host*>(ptr);
    ++host.prepare_calls;
    if (!host.allow)
      return 0;
    if (host.install) {
      auto* api = rime_get_api();
      if (!api->find_module("levers"))
        return 0;
      Write(host.user / "weasel.custom.yaml",
            "patch:\n  style/font_point: 23\n");
    }
    return 1;
  } catch (...) {
    return 0;
  }
}

int Capture(void* ptr, int kind, const char*, size_t) noexcept {
  if (kind == 0)
    ++static_cast<Host*>(ptr)->lines_printed;
  return 1;
}

void Native(const WeaselDeployerSettings& settings, Host& host) {
  auto* api = rime_get_api();
  RIME_STRUCT(RimeTraits, traits);
  traits.shared_data_dir = settings.shared_data_dir;
  traits.prebuilt_data_dir = settings.shared_data_dir;
  traits.user_data_dir = settings.user_data_dir;
  traits.log_dir = settings.log_dir;
  traits.distribution_name = settings.distribution_name;
  traits.distribution_code_name = settings.distribution_code_name;
  traits.distribution_version = settings.distribution_version;
  traits.app_name = settings.app_name;
  api->setup(&traits);
  api->deployer_initialize(nullptr);
  const int ready = Prepare(&host);
  if (ready) {
    api->deploy();
    api->deploy_config_file("weasel.yaml", "config_version");
  }
  api->finalize();
  Assert(ready != 0, "native workspace preparation failed");
}

template <typename F>
double TimeMs(F&& fn) {
  const auto start = std::chrono::steady_clock::now();
  fn();
  return std::chrono::duration<double, std::milli>(
             std::chrono::steady_clock::now() - start)
      .count();
}

double Median(std::vector<double> values) {
  std::sort(values.begin(), values.end());
  return values[values.size() / 2];
}

void Verify(const fs::path& old_user,
            const fs::path& new_user,
            const char* version) {
  const auto old_weasel = Read(old_user / "build/weasel.yaml");
  const auto new_weasel = Read(new_user / "build/weasel.yaml");
  Assert(old_weasel == new_weasel &&
             new_weasel.find("font_point: 23") != std::string::npos &&
             new_weasel.find(version) != std::string::npos,
         "frontend configuration or first-run override differs");
  Assert(Read(old_user / "build/test.schema.yaml") ==
                 Read(new_user / "build/test.schema.yaml") &&
             Read(old_user / "build/test.table.bin") ==
                 Read(new_user / "build/test.table.bin"),
         "compiled scheme differs");
}

}  // namespace

int WorkspaceParity() {
  RimeSetLogHandler(Quiet, nullptr);
  const auto scratch =
      fs::temp_directory_path() /
      ("weasel-deploy-parity-" + std::to_string(GetCurrentProcessId()) + "-" +
       std::to_string(GetTickCount64()));
  Assert(fs::create_directory(scratch), "workspace test root already exists");
  constexpr int rounds = 9;
  struct Sample {
    double old_ms, new_ms;
  };
  std::vector<Sample> install, redeploy;
  for (int round = 0; round < rounds; ++round) {
    const auto root = scratch / std::to_string(round);
    const auto shared = root / "shared";
    const auto old_user = root / "native";
    const auto new_user = root / "rust";
    fs::create_directories(shared);
    fs::create_directories(old_user);
    fs::create_directories(new_user);
    Write(shared / "default.yaml", kDefault);
    Write(shared / "test.schema.yaml", kSchema);
    Write(shared / "test.dict.yaml",
          "---\nname: test\nversion: '1.0'\n...\nword\ta\n");
    Write(shared / "weasel.yaml",
          "config_version: '1.0'\nstyle:\n  font_point: 12\n");

    const auto shared_utf8 = shared.u8string();
    const auto old_utf8 = old_user.u8string();
    const auto new_utf8 = new_user.u8string();
    const WeaselDeployerSettings old_settings{
        shared_utf8.c_str(), old_utf8.c_str(), "", "Fixture", "weasel", "0.0.0",
        "rime.weasel-test"};
    auto new_settings = old_settings;
    new_settings.user_data_dir = new_utf8.c_str();
    const auto pair = [&](bool installing) {
      Host old_host{old_user, installing}, new_host{new_user, installing};
      auto old = [&] { Native(old_settings, old_host); };
      auto modern = [&] {
        Assert(weasel_deployer_update_workspace(&new_settings, &new_host,
                                                Prepare, Capture) == 0,
               "Rust workspace update failed");
      };
      Sample result;
      if (round % 2 == 0) {
        result.old_ms = TimeMs(old);
        result.new_ms = TimeMs(modern);
      } else {
        result.new_ms = TimeMs(modern);
        result.old_ms = TimeMs(old);
      }
      Assert(old_host.prepare_calls == 1 && new_host.prepare_calls == 1 &&
                 new_host.lines_printed == 0,
             "workspace preparation order or output changed");
      return result;
    };

    if (round == 0) {
      Host rejected{new_user, false, false};
      Assert(weasel_deployer_update_workspace(&new_settings, &rejected, Prepare,
                                              Capture) == 1 &&
                 rejected.prepare_calls == 1 &&
                 !fs::exists(new_user / "build") &&
                 !fs::exists(new_user / "installation.yaml"),
             "maintenance veto must not run deploy tasks");
    }
    install.push_back(pair(true));
    Verify(old_user, new_user, "1.0");
    Write(shared / "weasel.yaml",
          "config_version: '1.1'\nstyle:\n  font_point: 15\n");
    fs::last_write_time(
        shared / "weasel.yaml",
        fs::file_time_type::clock::now() + std::chrono::seconds(2));
    redeploy.push_back(pair(false));
    Verify(old_user, new_user, "1.1");
  }

  const auto print = [](const char* stage, const std::vector<Sample>& samples) {
    std::vector<double> old, modern, difference;
    for (const auto& sample : samples) {
      old.push_back(sample.old_ms);
      modern.push_back(sample.new_ms);
      difference.push_back(sample.new_ms - sample.old_ms);
    }
    std::cout << stage << " (ms median): C++ " << Median(old) << ", Rust "
              << Median(modern) << ", paired Rust-C++ " << Median(difference)
              << '\n';
  };
  std::cout
      << "Workspace artifacts and simulated first-run settings match after "
      << rounds
      << " paired installs and redeployments; maintenance veto passed.\n"
      << std::fixed << std::setprecision(3);
  print("install", install);
  print("redeploy", redeploy);
  return 0;
}
