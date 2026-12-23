#include <gtest/gtest.h>
#define NOMINMAX
#include <windows.h>
#include <weasel_engine.h>
#include <weasel_engine_snapshot.h>
#include <weasel_engine_config.h>
#include <RimeWithWeasel.h>
#include <weasel_engine_policy.h>
#include <weasel_engine_runtime.h>
#include <weasel_session_registry.h>
#include <KeyEvent.h>
#include <algorithm>
#include <chrono>
#include <iostream>
#include <filesystem>
#include <fstream>
#include <memory>
#include <string>
#include <string_view>
#include <vector>
#include <optional>
#include <variant>
#include <stdexcept>

namespace {
using EnginePtr = std::unique_ptr<WeaselEngine, decltype(&weasel_engine_free)>;

bool LegacyProcess(RimeApi* api,
                   RimeSessionId id,
                   uint16_t code,
                   uint16_t mask) {
  const int expanded = (mask & 0xff) | ((mask & 0xff00) << 16);
  const bool handled = api->process_key(id, code, expanded);
  if (!handled && !(mask & ibus::RELEASE_MASK)) {
    const bool exits =
        code == ibus::Escape || ((mask & ibus::CONTROL_MASK) &&
                                 (code == ibus::XK_c || code == ibus::XK_C ||
                                  code == ibus::XK_bracketleft));
    if (exits && api->get_option(id, "vim_mode") &&
        !api->get_option(id, "ascii_mode"))
      api->set_option(id, "ascii_mode", True);
  }
  return handled;
}

static_assert(ibus::RELEASE_MASK == (1 << 14));
static_assert(ibus::CONTROL_MASK == 4 && ibus::Escape == 0xff1b);
static_assert(ibus::XK_c == 0x63 && ibus::XK_C == 0x43 &&
              ibus::XK_bracketleft == 0x5b);

std::string Utf8(const std::filesystem::path& path) {
  const auto text = path.u8string();
  return {text.begin(), text.end()};
}

struct Snapshot {
  bool has_commit = false;
  bool has_context = false;
  bool has_status = false;
  std::string commit;
  std::string preedit;
  std::optional<std::string> preview;
  std::vector<std::string> candidates;
  std::vector<std::string> comments;
  std::vector<std::variant<std::string, uint16_t>> labels;
  std::string schema_id, schema_name;
  int length = 0, cursor = 0, start = 0, end = 0;
  int highlight = 0, page = 0;
  bool last_page = false;
  bool ascii = false, composing = false, disabled = false, full_shape = false;
  bool simplified = false, traditional = false, ascii_punct = false;
  bool operator==(const Snapshot&) const = default;
};

Snapshot Read(RimeApi* api, RimeSessionId id) {
  Snapshot result;
  RIME_STRUCT(RimeCommit, commit);
  if (api->get_commit(id, &commit)) {
    result.has_commit = true;
    if (commit.text)
      result.commit = commit.text;
    api->free_commit(&commit);
  }
  RIME_STRUCT(RimeContext, context);
  if (api->get_context(id, &context)) {
    result.has_context = true;
    if (context.composition.preedit)
      result.preedit = context.composition.preedit;
    if (context.commit_text_preview)
      result.preview = context.commit_text_preview;
    result.length = context.composition.length;
    result.cursor = context.composition.cursor_pos;
    result.start = context.composition.sel_start;
    result.end = context.composition.sel_end;
    result.highlight = context.menu.highlighted_candidate_index;
    result.page = context.menu.page_no;
    result.last_page = !!context.menu.is_last_page;
    for (int i = 0; i < context.menu.num_candidates; ++i) {
      const auto& candidate = context.menu.candidates[i];
      result.candidates.emplace_back(candidate.text ? candidate.text : "");
      result.comments.emplace_back(candidate.comment ? candidate.comment : "");
      if (RIME_STRUCT_HAS_MEMBER(context, context.select_labels) &&
          context.select_labels)
        result.labels.emplace_back(std::string(context.select_labels[i]));
      else if (context.menu.select_keys)
        result.labels.emplace_back(
            static_cast<uint16_t>(context.menu.select_keys[i]));
      else
        result.labels.emplace_back(static_cast<uint16_t>('0' + (i + 1) % 10));
    }
    api->free_context(&context);
  }
  RIME_STRUCT(RimeStatus, status);
  if (api->get_status(id, &status)) {
    result.has_status = true;
    result.schema_id = status.schema_id ? status.schema_id : "";
    result.schema_name = status.schema_name ? status.schema_name : "";
    result.ascii = !!status.is_ascii_mode;
    result.composing = !!status.is_composing;
    result.disabled = !!status.is_disabled;
    result.full_shape = !!status.is_full_shape;
    result.simplified = !!status.is_simplified;
    result.traditional = !!status.is_traditional;
    result.ascii_punct = !!status.is_ascii_punct;
    api->free_status(&status);
  }
  return result;
}

Snapshot ReadMigrated(const WeaselEngine* engine,
                      RimeSessionId id,
                      bool verify_bounds = true) {
  Snapshot result;
  result.has_commit =
      weasel::engine::WithCommit(engine, id, [&](const auto& commit) {
        if (commit.text)
          result.commit = commit.text;
      });
  result.has_context =
      weasel::engine::WithContext(engine, id, [&](const auto& context) {
        if (context.preedit)
          result.preedit = context.preedit;
        if (context.commit_preview)
          result.preview = context.commit_preview;
        result.length = context.length;
        result.cursor = context.cursor_pos;
        result.start = context.sel_start;
        result.end = context.sel_end;
        result.highlight = context.highlighted;
        result.page = context.page_no;
        result.last_page = !!context.is_last_page;
        for (size_t i = 0; i < context.num_candidates; ++i) {
          WeaselCandidateView candidate{};
          if (!weasel_engine_candidate_at(&context, i, &candidate)) {
            ADD_FAILURE() << "Cannot read candidate " << i;
            continue;
          }
          result.candidates.emplace_back(candidate.text ? candidate.text : "");
          result.comments.emplace_back(candidate.comment ? candidate.comment
                                                         : "");
          if (candidate.label)
            result.labels.emplace_back(std::string(candidate.label));
          else
            result.labels.emplace_back(candidate.label_unit);
        }
        if (verify_bounds) {
          WeaselCandidateView invalid{};
          EXPECT_FALSE(weasel_engine_candidate_at(
              &context, context.num_candidates, &invalid));
        }
      });
  result.has_status =
      weasel::engine::WithStatus(engine, id, [&](const auto& status) {
        result.schema_id = status.schema_id ? status.schema_id : "";
        result.schema_name = status.schema_name ? status.schema_name : "";
        result.ascii = !!status.ascii_mode;
        result.composing = !!status.composing;
        result.disabled = !!status.disabled;
        result.full_shape = !!status.full_shape;
        result.simplified = !!status.simplified;
        result.traditional = !!status.traditional;
        result.ascii_punct = !!status.ascii_punct;
      });
  return result;
}

class EngineFixture : public testing::Test {
 protected:
  void SetUp() override {
    // The test's entire runtime is disposable and never touches the live IME.
    const auto suffix = std::to_wstring(GetCurrentProcessId()) + L"-" +
                        std::to_wstring(GetTickCount64());
    root =
        std::filesystem::temp_directory_path() / (L"weasel-engine-" + suffix);
    std::filesystem::create_directories(root / "shared");
    std::filesystem::create_directories(root / "user");
    std::filesystem::create_directories(root / "log");
    std::ofstream(root / "shared/default.yaml") << R"yaml(config_version: '1.0'
schema_list:
  - schema: fixture
menu:
  page_size: 3
fixture:
  enabled: true
  number: -42
  text: "fixture value long enough"
  empty: ""
  empty_map: {}
  nested:
    alpha: true
    beta: false
  items: [one, two]
app_options:
  EXAMPLE.EXE:
    ascii_mode: true
    inline_preedit: false
show_notifications: [ascii_mode, schema]
style:
  font_face: 'Segoe UI'
  font_point: 17
  inline_preedit: true
  color_scheme: test
preset_color_schemes:
  test:
    color_format: rgba
    back_color: '#12345678'
    text_color: '#112233'
ascii_composer:
  switch_key:
    Shift_L: noop
)yaml";
    std::ofstream(root / "shared/fixture.schema.yaml") << R"yaml(schema:
  schema_id: fixture
  name: Fixture
  version: '1.0'
switches:
  - name: ascii_mode
    reset: 0
    states: [Local, ASCII]
  - name: vim_mode
    reset: 1
engine:
  processors: [ascii_composer, speller, selector, navigator, express_editor]
  segmentors: [ascii_segmentor, abc_segmentor, fallback_segmentor]
  translators: [table_translator]
speller:
  alphabet: abcdefghijklmnopqrstuvwxyz
translator:
  dictionary: fixture
  enable_user_dict: false
style:
  inline_preedit: true
show_notifications: false
menu:
  page_size: 3
)yaml";
    std::ofstream(root / "shared/fixture.dict.yaml") << R"yaml(---
name: fixture
version: '1.0'
sort: by_weight
...
一	yi	10
衣	yi	9
医	yi	8
依	yi	7
伊	yi	6
移	yi	5
意	yi	4
你	ni	10
好	hao	10
)yaml";
  }

  void TearDown() override {
    std::error_code error;
    if (!root.empty())
      std::filesystem::remove_all(root, error);
  }

  std::filesystem::path root;
};

class EngineParity : public EngineFixture {
 protected:
  void SetUp() override {
    EngineFixture::SetUp();
    api = rime_get_api();
    ASSERT_NE(api, nullptr);
    const auto shared = Utf8(root / "shared");
    const auto user = Utf8(root / "user");
    const auto log = Utf8(root / "log");
    RIME_STRUCT(RimeTraits, traits);
    traits.shared_data_dir = shared.c_str();
    traits.user_data_dir = user.c_str();
    traits.log_dir = log.c_str();
    traits.app_name = "rime.weasel.engine.test";
    traits.distribution_name = "Weasel engine test";
    traits.distribution_code_name = "weasel-test";
    traits.distribution_version = "1.0";
    api->setup(&traits);
    api->initialize(nullptr);
    initialized = true;
    if (api->start_maintenance(True))
      api->join_maintenance_thread();
    engine.reset(weasel_engine_new(api));
    ASSERT_NE(engine, nullptr);
    legacy = api->create_session();
    migrated = weasel_engine_create(engine.get());
    ASSERT_NE(legacy, 0u);
    ASSERT_NE(migrated, 0u);
    ASSERT_TRUE(api->select_schema(legacy, "fixture"));
    ASSERT_TRUE(api->select_schema(migrated, "fixture"));
    ASSERT_TRUE(weasel_engine_find(engine.get(), migrated));
  }

  void TearDown() override {
    if (engine && migrated)
      weasel_engine_destroy(engine.get(), migrated);
    if (api && legacy)
      api->destroy_session(legacy);
    engine.reset();
    if (initialized)
      api->finalize();
    EngineFixture::TearDown();
  }

  void Key(uint16_t code, uint16_t mask = 0) {
    SCOPED_TRACE(testing::Message() << code << ":" << mask);
    EXPECT_EQ(LegacyProcess(api, legacy, code, mask),
              !!weasel_engine_process_key(engine.get(), migrated, code, mask));
    EXPECT_EQ(Read(api, legacy), ReadMigrated(engine.get(), migrated));
  }

  void InputYi() {
    Key('y');
    Key('i');
    ASSERT_GE(ReadMigrated(engine.get(), migrated).candidates.size(), 2u);
  }

  RimeApi* api = nullptr;
  EnginePtr engine{nullptr, weasel_engine_free};
  RimeSessionId legacy = 0;
  RimeSessionId migrated = 0;
  bool initialized = false;
};

TEST_F(EngineFixture, OwnedRuntimeLifecycleAndNotifications) {
  auto* api = rime_get_api();
  ASSERT_NE(api, nullptr);
  const auto shared = Utf8(root / "shared");
  const auto user = Utf8(root / "user");
  const auto log = Utf8(root / "log");
  const WeaselRuntimeTraits traits{shared.c_str(),
                                   user.c_str(),
                                   nullptr,
                                   "Weasel engine test",
                                   "weasel-test",
                                   "1.0",
                                   "rime.weasel.engine.test",
                                   log.c_str()};
  EnginePtr engine{weasel_engine_prepare(&traits), weasel_engine_free};
  ASSERT_NE(engine, nullptr);
  EXPECT_EQ(weasel_engine_create(engine.get()), 0u);
  ASSERT_EQ(weasel_engine_start(engine.get()), 1);
  std::unique_ptr<WeaselSessionRegistry, decltype(&weasel_sessions_free)>
      sessions{weasel_sessions_new(1234), weasel_sessions_free};
  const auto ipc = weasel_sessions_create(sessions.get(), engine.get());
  ASSERT_NE(ipc, 0u);
  const auto id = weasel_sessions_lookup(sessions.get(), ipc);
  ASSERT_NE(id, 0u);
  ASSERT_TRUE(weasel_engine_select_schema(engine.get(), id, "fixture"));
  weasel::engine::WithNotification(engine.get(), [](const auto&) {});
  auto expect_label = [&](const char* value, const char* label) {
    EXPECT_TRUE(weasel::engine::WithNotification(
        engine.get(), [&](const WeaselNotificationView& event) {
          EXPECT_STREQ(event.kind, "option");
          EXPECT_STREQ(event.value, value);
          EXPECT_STREQ(event.option_name, "ascii_mode");
          EXPECT_STREQ(event.label, label);
        }));
    EXPECT_FALSE(
        weasel::engine::WithNotification(engine.get(), [](const auto&) {}));
  };
  weasel_engine_set_option(engine.get(), id, "ascii_mode", True);
  expect_label("ascii_mode", "ASCII");
  weasel_engine_set_option(engine.get(), id, "ascii_mode", False);
  expect_label("!ascii_mode", "Local");
  weasel_engine_set_option(engine.get(), id, "ascii_mode", True);
  weasel_engine_set_option(engine.get(), id, "ascii_mode", False);
  expect_label("!ascii_mode", "Local");

  weasel_sessions_set_global_ascii(sessions.get(), True);
  weasel_sessions_record_ascii(sessions.get(), ipc, True);
  const auto peer = weasel_sessions_create(sessions.get(), engine.get());
  ASSERT_NE(peer, 0u);
  const auto peer_id = weasel_sessions_lookup(sessions.get(), peer);
  EXPECT_TRUE(weasel_engine_option(engine.get(), peer_id, "ascii_mode"));
  weasel_sessions_observe_ascii(sessions.get(), engine.get(), ipc, False);
  EXPECT_FALSE(weasel_engine_option(engine.get(), peer_id, "ascii_mode"));
  weasel_sessions_set_active(sessions.get(), peer);
  weasel_sessions_set_option(sessions.get(), engine.get(), 0, "ascii_mode",
                             True);
  EXPECT_TRUE(weasel_engine_option(engine.get(), peer_id, "ascii_mode"));
  EXPECT_TRUE(weasel_engine_option(engine.get(), id, "ascii_mode"));
  weasel_sessions_set_synced(sessions.get(), peer, True);
  EXPECT_TRUE(weasel_sessions_synced(sessions.get(), peer));
  weasel_sessions_remove(sessions.get(), engine.get(), peer);
  EXPECT_FALSE(weasel_engine_find(engine.get(), peer_id));
  EXPECT_EQ(weasel_sessions_lookup(sessions.get(), peer), 0u);
  weasel_sessions_clear(sessions.get(), engine.get());
  EXPECT_FALSE(weasel_engine_find(engine.get(), id));
  EXPECT_EQ(weasel_sessions_active(sessions.get()), 0u);
  EXPECT_EQ(weasel_sessions_lookup(sessions.get(), ipc), 0u);
  weasel_engine_stop(engine.get());
  weasel_engine_stop(engine.get());
  EXPECT_FALSE(weasel_engine_find(engine.get(), id));
  EXPECT_EQ(weasel_engine_create(engine.get()), 0u);
  EXPECT_FALSE(
      weasel::engine::WithStatus(engine.get(), id, [](const auto&) {}));
  EXPECT_FALSE(
      weasel::engine::WithNotification(engine.get(), [](const auto&) {}));
  ASSERT_GE(weasel_engine_start(engine.get()), 0);
  EXPECT_FALSE(weasel_engine_find(engine.get(), id));
  const auto next = weasel_sessions_create(sessions.get(), engine.get());
  EXPECT_GT(next, peer);
  EXPECT_EQ(weasel_sessions_lookup(sessions.get(), ipc), 0u);
  EXPECT_EQ(weasel_sessions_lookup(sessions.get(), peer), 0u);
  const auto restarted = weasel_sessions_lookup(sessions.get(), next);
  ASSERT_NE(restarted, 0u);
  ASSERT_TRUE(weasel_engine_select_schema(engine.get(), restarted, "fixture"));
  EXPECT_NE(restarted, id);
  EXPECT_FALSE(weasel_engine_destroy(engine.get(), id));
  EXPECT_TRUE(weasel_engine_process_key(engine.get(), restarted, 'y', 0));
  EXPECT_TRUE(weasel_engine_process_key(engine.get(), restarted, 'i', 0));
  EXPECT_GE(ReadMigrated(engine.get(), restarted).candidates.size(), 2u);
  // Compare the production path with a native oracle in the same initialized
  // fixture, with the same notification handler and warmed dictionary.
  // Only this test creates an independent native session; production owns
  // every session through the Rust API.
  {
    struct NativeOracle {
      RimeApi* api;
      RimeSessionId id;
      ~NativeOracle() {
        if (id)
          api->destroy_session(id);
      }
    } native{api, api->create_session()};
    ASSERT_NE(native.id, 0u);
    ASSERT_TRUE(api->select_schema(native.id, "fixture"));
    api->set_option(native.id, "ascii_mode", False);
    weasel_engine_set_option(engine.get(), restarted, "ascii_mode", False);
    weasel_engine_clear(engine.get(), restarted);
    constexpr int iterations = 2000;
    auto old_run = [&] {
      for (int i = 0; i < iterations; ++i) {
        LegacyProcess(api, native.id, 'y', 0);
        LegacyProcess(api, native.id, 'i', 0);
        api->clear_composition(native.id);
      }
    };
    auto new_run = [&] {
      for (int i = 0; i < iterations; ++i) {
        weasel_engine_process_key(engine.get(), restarted, 'y', 0);
        weasel_engine_process_key(engine.get(), restarted, 'i', 0);
        weasel_engine_clear(engine.get(), restarted);
      }
    };
    auto measure = [&](auto&& run) {
      const auto begin = std::chrono::steady_clock::now();
      run();
      return std::chrono::duration<double, std::micro>(
                 std::chrono::steady_clock::now() - begin)
                 .count() /
             iterations;
    };
    old_run();
    new_run();
    double native_us = 1e9, managed_us = 1e9;
    for (int i = 0; i < 5; ++i) {
      if (i % 2 == 0) {
        native_us = std::min(native_us, measure(old_run));
        managed_us = std::min(managed_us, measure(new_run));
      } else {
        managed_us = std::min(managed_us, measure(new_run));
        native_us = std::min(native_us, measure(old_run));
      }
    }
    EXPECT_EQ(Read(api, native.id), ReadMigrated(engine.get(), restarted));
    std::cout << "Owned runtime (yi + clear, minimum of five): native "
              << native_us << " us, managed " << managed_us
              << " us per sequence\n";
  }
  engine.reset();
}

TEST_F(EngineParity, KeysCandidatesCommitAndClear) {
  InputYi();
  EXPECT_EQ(!!api->highlight_candidate_on_current_page(legacy, 1),
            !!weasel_engine_highlight(engine.get(), migrated, 1));
  EXPECT_EQ(Read(api, legacy), ReadMigrated(engine.get(), migrated));
  EXPECT_EQ(!!api->change_page(legacy, False),
            !!weasel_engine_change_page(engine.get(), migrated, False));
  EXPECT_EQ(Read(api, legacy), ReadMigrated(engine.get(), migrated));
  EXPECT_EQ(!!api->change_page(legacy, True),
            !!weasel_engine_change_page(engine.get(), migrated, True));
  EXPECT_EQ(Read(api, legacy), ReadMigrated(engine.get(), migrated));
  EXPECT_EQ(!!api->select_candidate_on_current_page(legacy, 0),
            !!weasel_engine_select(engine.get(), migrated, 0));
  const auto a = Read(api, legacy);
  const auto b = ReadMigrated(engine.get(), migrated);
  EXPECT_EQ(a, b);
  EXPECT_FALSE(b.commit.empty());
  InputYi();
  EXPECT_EQ(!!api->commit_composition(legacy),
            !!weasel_engine_commit(engine.get(), migrated));
  EXPECT_EQ(Read(api, legacy), ReadMigrated(engine.get(), migrated));
  InputYi();
  api->clear_composition(legacy);
  weasel_engine_clear(engine.get(), migrated);
  EXPECT_EQ(Read(api, legacy), ReadMigrated(engine.get(), migrated));
  EXPECT_FALSE(ReadMigrated(engine.get(), migrated).composing);
  for (auto code :
       {ibus::Escape, ibus::XK_c, ibus::XK_C, ibus::XK_bracketleft}) {
    for (auto mask : {0, 4, 1 << 14, (1 << 14) | 4}) {
      api->set_option(legacy, "ascii_mode", False);
      weasel_engine_set_option(engine.get(), migrated, "ascii_mode", False);
      api->set_option(legacy, "vim_mode", True);
      weasel_engine_set_option(engine.get(), migrated, "vim_mode", True);
      Key(code, mask);
      EXPECT_EQ(!!api->get_option(legacy, "ascii_mode"),
                !!weasel_engine_option(engine.get(), migrated, "ascii_mode"));
    }
  }
  EXPECT_TRUE(weasel_engine_destroy(engine.get(), migrated));
  EXPECT_FALSE(weasel_engine_find(engine.get(), migrated));
  migrated = 0;
}

TEST_F(EngineParity, ConfigAndPropertyParity) {
  auto config = weasel::engine::OpenConfig(engine.get(), "default");
  ASSERT_NE(config, nullptr);
  RimeConfig native{};
  ASSERT_TRUE(api->config_open("default", &native));
  struct NativeClose {
    RimeApi* api;
    RimeConfig* config;
    ~NativeClose() { api->config_close(config); }
  } close{api, &native};
  for (auto key : {"fixture/enabled", "fixture/missing", "fixture/text"}) {
    Bool expected = false, actual = false;
    EXPECT_EQ(!!api->config_get_bool(&native, key, &expected),
              !!weasel_engine_config_bool(config.get(), key, &actual));
    EXPECT_EQ(expected, actual);
  }
  for (auto key : {"fixture/number", "fixture/missing", "fixture/text"}) {
    int expected = 123, actual = 123;
    EXPECT_EQ(!!api->config_get_int(&native, key, &expected),
              !!weasel_engine_config_int(config.get(), key, &actual));
    EXPECT_EQ(expected, actual);
  }
  for (auto key : {"fixture/text", "fixture/empty", "fixture/missing"}) {
    char expected[8] = "old", actual[8] = "old";
    EXPECT_EQ(!!api->config_get_string(&native, key, expected, 7),
              !!weasel_engine_config_string(config.get(), key, actual, 7));
    EXPECT_EQ(std::string_view(expected, 8), std::string_view(actual, 8));
  }
  for (const bool list : {false, true}) {
    const char* path = list ? "fixture/items" : "fixture/nested";
    std::vector<std::pair<std::string, std::string>> old_entries, new_entries;
    RimeConfigIterator iter{};
    ASSERT_TRUE(list ? api->config_begin_list(&iter, &native, path)
                     : api->config_begin_map(&iter, &native, path));
    while (api->config_next(&iter))
      old_entries.emplace_back(iter.key, iter.path);
    api->config_end(&iter);
    ASSERT_TRUE(weasel::engine::ForEachEntry(
        config.get(), path, list, [&](const char* key, const char* child) {
          new_entries.emplace_back(key ? key : "", child);
          // Nested reads are part of the Server's per-app options behavior.
          char expected[128]{}, actual[128]{};
          EXPECT_EQ(!!api->config_get_string(&native, child, expected,
                                             sizeof(expected)),
                    !!weasel_engine_config_string(config.get(), child, actual,
                                                  sizeof(actual)));
          EXPECT_STREQ(expected, actual);
        }));
    EXPECT_EQ(old_entries, new_entries);
  }
  EXPECT_TRUE(weasel_engine_config_is_map(config.get(), "fixture/empty_map"));
  EXPECT_FALSE(weasel_engine_config_is_map(config.get(), "fixture/missing"));
  EXPECT_THROW(
      weasel::engine::ForEachEntry(config.get(), "fixture/nested", false,
                                   [](const char*, const char*) {
                                     throw std::runtime_error("nested visitor");
                                   }),
      std::runtime_error);
  char theme[256]{};
  EXPECT_TRUE(weasel_engine_config_string(config.get(), "fixture/text", theme,
                                          sizeof(theme)));
  EXPECT_STREQ(theme, "fixture value long enough");
  auto schema = weasel::engine::OpenSchema(engine.get(), "fixture");
  ASSERT_NE(schema, nullptr);
  int inline_value = -1;
  EXPECT_FALSE(weasel_engine_config_int(schema.get(), "style/not_present",
                                        &inline_value));
  EXPECT_EQ(inline_value, -1);

  const std::string long_name(300, 'x');
  for (auto value : {"explorer.exe", long_name.c_str(), "", "other.exe"}) {
    api->set_property(legacy, "client_app", value);
    weasel_engine_set_property(engine.get(), migrated, "client_app", value);
    for (size_t cap : {49u, 255u}) {
      char expected[256] = "old", actual[256] = "old";
      EXPECT_EQ(!!api->get_property(legacy, "client_app", expected, cap),
                !!weasel_engine_get_property(engine.get(), migrated,
                                             "client_app", actual, cap));
      EXPECT_EQ(std::string_view(expected, sizeof(expected)),
                std::string_view(actual, sizeof(actual)));
    }
  }
}

TEST_F(EngineParity, StyleReaderUsesSafeConfigAndMatchesNative) {
  auto config = weasel::engine::OpenConfig(engine.get(), "default");
  ASSERT_NE(config, nullptr);
  RimeConfig native{};
  ASSERT_TRUE(api->config_open("default", &native));
  struct NativeClose {
    RimeApi* api;
    RimeConfig* config;
    ~NativeClose() { api->config_close(config); }
  } close{api, &native};
  weasel::UIStyle expected, actual;
  LoadWeaselUIStyle(&native, expected, true, "");
  ASSERT_TRUE(weasel::ResolveUIStyle(weasel::engine::StyleReader(config.get()),
                                     actual, true, {}, false));
#define CHECK(field) EXPECT_EQ(expected.field, actual.field) << #field;
#define STYLE_INT(field) CHECK(field)
#define STYLE_FLAG(field) CHECK(field)
#define STYLE_ENUM(field) CHECK(field)
#define STYLE_COLOR(field) CHECK(field)
#include "../../rust/weasel-core/fields.inc"
#undef STYLE_COLOR
#undef STYLE_ENUM
#undef STYLE_FLAG
#undef STYLE_INT
  CHECK(font_face)
  CHECK(label_font_face)
  CHECK(comment_font_face)
  CHECK(label_text_format)
  CHECK(mark_text)
#undef CHECK
}

TEST_F(EngineParity, ApplicationPolicyAndNotificationConfig) {
  std::unique_ptr<WeaselEnginePolicy, decltype(&weasel_policy_free)> policy(
      weasel_policy_new(), weasel_policy_free);
  auto config = weasel::engine::OpenConfig(engine.get(), "default");
  ASSERT_NE(config, nullptr);
  weasel_policy_load_apps(policy.get(), config.get());
  weasel_policy_load_notifications(policy.get(), config.get(), true);
  int show = 0;
  EXPECT_TRUE(weasel_policy_schema_notice(policy.get()));
  EXPECT_EQ(weasel_policy_notice(policy.get(), "option", "!ascii_mode",
                                 "ascii_mode", false, true, &show),
            WeaselNotice::Ascii);
  EXPECT_TRUE(show);
  EXPECT_EQ(weasel_policy_notice(policy.get(), "option", "full_shape",
                                 "full_shape", false, false, &show),
            WeaselNotice::FullShape);
  EXPECT_FALSE(show);

  // Client setup applies general options, then the initial base inline mode.
  weasel_policy_configure_client(policy.get(), engine.get(), migrated,
                                 "example.exe", true);
  EXPECT_TRUE(api->get_option(migrated, "ascii_mode"));
  EXPECT_TRUE(api->get_option(migrated, "inline_preedit"));
  EXPECT_FALSE(api->get_option(migrated, "soft_cursor"));
  // An app override wins over the schema and base.
  EXPECT_EQ(
      weasel_policy_inline(policy.get(), engine.get(), migrated, true, true),
      0);
  EXPECT_FALSE(api->get_option(migrated, "inline_preedit"));
  weasel_policy_set_inline(engine.get(), migrated, false);
  EXPECT_TRUE(api->get_option(migrated, "soft_cursor"));
  EXPECT_EQ(
      weasel_policy_inline(policy.get(), engine.get(), migrated, false, true),
      -1);
  api->set_property(migrated, "client_app", "unconfigured.exe");
  EXPECT_EQ(
      weasel_policy_inline(policy.get(), engine.get(), migrated, false, false),
      1);
  auto schema = weasel::engine::OpenSchema(engine.get(), "fixture");
  ASSERT_NE(schema, nullptr);
  weasel_policy_load_notifications(policy.get(), schema.get(), false);
  EXPECT_FALSE(weasel_policy_schema_notice(policy.get()));
  weasel_policy_notice(policy.get(), "option", "ascii_mode", "ascii_mode",
                       false, false, &show);
  EXPECT_FALSE(show);
  weasel_policy_notice(policy.get(), "deploy", "success", "", true, false,
                       &show);
  EXPECT_TRUE(show);
}

TEST_F(EngineParity, PropertyLookupBenchmark) {
  api->set_property(legacy, "client_app", "explorer.exe");
  weasel_engine_set_property(engine.get(), migrated, "client_app",
                             "explorer.exe");
  constexpr int iterations = 100000;
  auto run = [&](auto&& get) {
    size_t total = 0;
    const auto begin = std::chrono::steady_clock::now();
    for (int i = 0; i < iterations; ++i) {
      char buffer[256]{};
      total += get(buffer) ? buffer[0] : 0;
    }
    EXPECT_EQ(total, size_t(iterations * 'e'));
    return std::chrono::duration<double, std::nano>(
               std::chrono::steady_clock::now() - begin)
               .count() /
           iterations;
  };
  double native = 1e9, rust = 1e9;
  auto old_read = [&](char* out) {
    return api->get_property(legacy, "client_app", out, 255);
  };
  auto new_read = [&](char* out) {
    return weasel_engine_get_property(engine.get(), migrated, "client_app", out,
                                      255);
  };
  for (int i = 0; i < 5; ++i) {
    if (i % 2 == 0) {
      native = std::min(native, run(old_read));
      rust = std::min(rust, run(new_read));
    } else {
      rust = std::min(rust, run(new_read));
      native = std::min(native, run(old_read));
    }
  }
  std::cout << "Session property lookup: native " << native << " ns, Rust "
            << rust << " ns per read\n";
}

// This benchmark exercises the actual fixture dictionary, not just the FFI.
// Run the same input/clear sequence in two independent sessions. Alternate
// measurement order to reduce warm-cache bias.
TEST_F(EngineParity, TypingBenchmark) {
  constexpr int iterations = 2000;
  auto old_run = [&] {
    for (int i = 0; i < iterations; ++i) {
      LegacyProcess(api, legacy, 'y', 0);
      LegacyProcess(api, legacy, 'i', 0);
      api->clear_composition(legacy);
    }
  };
  auto new_run = [&] {
    for (int i = 0; i < iterations; ++i) {
      weasel_engine_process_key(engine.get(), migrated, 'y', 0);
      weasel_engine_process_key(engine.get(), migrated, 'i', 0);
      weasel_engine_clear(engine.get(), migrated);
    }
  };
  old_run();
  new_run();
  auto measure = [](auto&& run) {
    const auto begin = std::chrono::steady_clock::now();
    run();
    return std::chrono::duration<double, std::micro>(
               std::chrono::steady_clock::now() - begin)
               .count() /
           iterations;
  };
  double legacy_us = 1e9, rust_us = 1e9;
  for (int i = 0; i < 5; ++i) {
    if (i % 2 == 0) {
      legacy_us = std::min(legacy_us, measure(old_run));
      rust_us = std::min(rust_us, measure(new_run));
    } else {
      rust_us = std::min(rust_us, measure(new_run));
      legacy_us = std::min(legacy_us, measure(old_run));
    }
  }
  std::cout << "Real dictionary (yi + clear, minimum of five): native "
            << legacy_us << " us, Rust " << rust_us << " us per sequence\n";
  EXPECT_EQ(Read(api, legacy), ReadMigrated(engine.get(), migrated));
}

TEST_F(EngineParity, SnapshotBenchmark) {
  InputYi();
  constexpr int iterations = 10000;
  auto run = [&](auto&& read) {
    size_t checksum = 0;
    const auto begin = std::chrono::steady_clock::now();
    for (int i = 0; i < iterations; ++i)
      checksum += read().candidates.size();
    EXPECT_GT(checksum, 0u);
    return std::chrono::duration<double, std::micro>(
               std::chrono::steady_clock::now() - begin)
               .count() /
           iterations;
  };
  double native = 1e9, rust = 1e9;
  auto old_read = [&] { return Read(api, legacy); };
  auto new_read = [&] { return ReadMigrated(engine.get(), migrated, false); };
  for (int i = 0; i < 5; ++i) {
    if (i % 2 == 0) {
      native = std::min(native, run(old_read));
      rust = std::min(rust, run(new_read));
    } else {
      rust = std::min(rust, run(new_read));
      native = std::min(native, run(old_read));
    }
  }
  std::cout << "Snapshot (commit, context, status): native " << native
            << " us, Rust " << rust << " us per read\n";
  EXPECT_EQ(old_read(), new_read());
}

// A deterministic fake is also useful for all unhandled key branches.
// Unlike a real schema, it lets us choose whether Rime consumes the key.
struct FakeState {
  bool handled = false;
  bool vim = true;
  bool ascii = false;
  int modifier = 0;
  int reads = 0;
  int writes = 0;
};
FakeState state;
Bool PolicyKey(RimeSessionId, int, int modifier) {
  state.modifier = modifier;
  return state.handled;
}
Bool PolicyOption(RimeSessionId, const char* name) {
  ++state.reads;
  return std::string_view{name} == "vim_mode" ? state.vim : state.ascii;
}
void PolicySet(RimeSessionId, const char* name, Bool enabled) {
  EXPECT_STREQ(name, "ascii_mode");
  ++state.writes;
  state.ascii = enabled;
}

TEST(EngineBridge, PreservesModifierBitsAndVimFallback) {
  RimeApi api = *rime_get_api();
  api.process_key = PolicyKey;
  api.get_option = PolicyOption;
  api.set_option = PolicySet;
  EnginePtr engine{weasel_engine_new(&api), weasel_engine_free};
  ASSERT_NE(engine, nullptr);
  for (unsigned mask = 0; mask <= 0xffff; ++mask) {
    state = {.handled = true};
    EXPECT_TRUE(weasel_engine_process_key(engine.get(), 1, 'a',
                                          static_cast<uint16_t>(mask)));
    EXPECT_EQ(static_cast<uint32_t>(state.modifier),
              (mask & 0xff) | ((mask & 0xff00) << 16));
    EXPECT_EQ(state.reads, 0);
    EXPECT_EQ(state.writes, 0);
  }
  for (auto code : {ibus::Escape, ibus::XK_c, ibus::XK_C, ibus::XK_bracketleft,
                    ibus::space}) {
    for (auto mask : {0, 4, 1 << 14, (1 << 14) | 4}) {
      for (bool handled : {false, true}) {
        for (bool vim : {false, true}) {
          for (bool ascii : {false, true}) {
            state = {.handled = handled, .vim = vim, .ascii = ascii};
            const bool old = LegacyProcess(&api, 1, code, mask);
            const auto expected = state;
            state = {.handled = handled, .vim = vim, .ascii = ascii};
            EXPECT_EQ(old,
                      !!weasel_engine_process_key(engine.get(), 1, code, mask));
            EXPECT_EQ(state.ascii, expected.ascii);
            EXPECT_EQ(state.reads, expected.reads);
            EXPECT_EQ(state.writes, expected.writes);
            EXPECT_EQ(state.modifier, expected.modifier);
          }
        }
      }
    }
  }
}

// Explicit labels, signed single-byte keys and numeric fallback all retain
// the legacy label semantics; resource destruction happens even on exception.
struct SnapshotFake {
  bool available = true;
  int labels = 0;
  int commits = 0, contexts = 0, statuses = 0;
  int freed_commits = 0, freed_contexts = 0, freed_statuses = 0;
};
SnapshotFake snapshots;
char fake_preedit[] = "a\xE4\xB8\xAD";
char fake_preview[] = "preview";
char fake_label[] = "\xE4\xB8\x80";
char fake_key[] = {static_cast<char>(0xe9), 0};
char fake_text[] = "candidate\\\t";
char fake_comment[] = "comment\n";
char fake_schema[] = "fixture";
RimeCandidate fake_candidates[] = {
    {fake_text, fake_comment, nullptr},
    {fake_text, nullptr, nullptr},
};
char* fake_labels[] = {fake_label, nullptr};
Bool FakeGetContext(RimeSessionId, RimeContext* context) {
  ++snapshots.contexts;
  EXPECT_EQ(context->data_size,
            sizeof(RimeContext) - sizeof(context->data_size));
  if (!snapshots.available)
    return False;
  context->composition.preedit = fake_preedit;
  context->composition.length = 4;
  context->composition.sel_start = 1;
  context->composition.sel_end = 4;
  context->composition.cursor_pos = 4;
  context->commit_text_preview = fake_preview;
  context->menu.page_size = 2;
  context->menu.num_candidates = 2;
  context->menu.candidates = fake_candidates;
  context->menu.highlighted_candidate_index = 1;
  context->menu.page_no = 3;
  context->menu.is_last_page = True;
  context->select_labels = snapshots.labels == 0 ? fake_labels : nullptr;
  context->menu.select_keys = snapshots.labels < 2 ? fake_key : nullptr;
  return True;
}
Bool FakeFreeContext(RimeContext*) {
  ++snapshots.freed_contexts;
  return True;
}
Bool FakeGetCommit(RimeSessionId, RimeCommit* commit) {
  ++snapshots.commits;
  EXPECT_EQ(commit->data_size, sizeof(RimeCommit) - sizeof(commit->data_size));
  if (!snapshots.available)
    return False;
  commit->text = fake_text;
  return True;
}
Bool FakeFreeCommit(RimeCommit*) {
  ++snapshots.freed_commits;
  return True;
}
Bool FakeGetStatus(RimeSessionId, RimeStatus* status) {
  ++snapshots.statuses;
  EXPECT_EQ(status->data_size, sizeof(RimeStatus) - sizeof(status->data_size));
  if (!snapshots.available)
    return False;
  status->schema_id = fake_schema;
  status->schema_name = fake_schema;
  status->is_ascii_mode = True;
  status->is_composing = True;
  status->is_simplified = True;
  status->is_ascii_punct = True;
  return True;
}
Bool FakeFreeStatus(RimeStatus*) {
  ++snapshots.freed_statuses;
  return True;
}

TEST(EngineBridge, SnapshotLabelsAndOwnership) {
  RimeApi api = *rime_get_api();
  api.get_context = FakeGetContext;
  api.free_context = FakeFreeContext;
  api.get_commit = FakeGetCommit;
  api.free_commit = FakeFreeCommit;
  api.get_status = FakeGetStatus;
  api.free_status = FakeFreeStatus;
  EnginePtr engine{weasel_engine_new(&api), weasel_engine_free};
  ASSERT_NE(engine, nullptr);
  snapshots = {};
  for (int labels = 0; labels < 3; ++labels) {
    snapshots.labels = labels;
    const auto snapshot = ReadMigrated(engine.get(), 1);
    EXPECT_TRUE(snapshot.has_context);
    EXPECT_EQ(snapshot.preedit, fake_preedit);
    EXPECT_EQ(snapshot.preview, fake_preview);
    EXPECT_EQ(snapshot.start, 1);
    EXPECT_EQ(snapshot.end, 4);
    EXPECT_EQ(snapshot.cursor, 4);
    EXPECT_EQ(snapshot.highlight, 1);
    EXPECT_EQ(snapshot.page, 3);
    EXPECT_TRUE(snapshot.last_page);
    EXPECT_EQ(snapshot.commit, fake_text);
    EXPECT_EQ(snapshot.schema_id, fake_schema);
    EXPECT_TRUE(snapshot.ascii && snapshot.composing && snapshot.simplified &&
                snapshot.ascii_punct);
    EXPECT_FALSE(snapshot.disabled || snapshot.full_shape ||
                 snapshot.traditional);
    ASSERT_EQ(snapshot.labels.size(), 2u);
    if (labels == 0)
      EXPECT_EQ(std::get<std::string>(snapshot.labels[0]), fake_label);
    else
      EXPECT_EQ(
          std::get<uint16_t>(snapshot.labels[0]),
          labels == 1 ? static_cast<uint16_t>(fake_key[0]) : uint16_t('1'));
    EXPECT_EQ(std::get<uint16_t>(snapshot.labels[1]), uint16_t('2'));
    EXPECT_EQ(snapshots.contexts, snapshots.freed_contexts);
    EXPECT_EQ(snapshots.commits, snapshots.freed_commits);
    EXPECT_EQ(snapshots.statuses, snapshots.freed_statuses);
  }
  EXPECT_THROW(weasel::engine::WithContext(
                   engine.get(), 1,
                   [](const auto&) { throw std::runtime_error("visitor"); }),
               std::runtime_error);
  EXPECT_THROW(weasel::engine::WithCommit(
                   engine.get(), 1,
                   [](const auto&) { throw std::runtime_error("visitor"); }),
               std::runtime_error);
  EXPECT_THROW(weasel::engine::WithStatus(
                   engine.get(), 1,
                   [](const auto&) { throw std::runtime_error("visitor"); }),
               std::runtime_error);
  EXPECT_EQ(snapshots.freed_contexts, 4);
  EXPECT_EQ(snapshots.freed_commits, 4);
  EXPECT_EQ(snapshots.freed_statuses, 4);
  snapshots.available = false;
  const auto absent = ReadMigrated(engine.get(), 1);
  EXPECT_FALSE(absent.has_context || absent.has_commit || absent.has_status);
  EXPECT_EQ(snapshots.freed_contexts, 4);
  EXPECT_EQ(snapshots.freed_commits, 4);
  EXPECT_EQ(snapshots.freed_statuses, 4);
  // A missing visitor must not consume a pending commit.
  EXPECT_FALSE(weasel_engine_visit_commit(engine.get(), 1, nullptr, nullptr));
  EXPECT_EQ(snapshots.commits, 5);
}

struct ConfigFake {
  int opened = 0, closed = 0;
  int begun = 0, ended = 0, advanced = 0;
  bool present = true;
};
ConfigFake config_fake;

Bool FakeOpenConfig(const char*, RimeConfig* config) {
  ++config_fake.opened;
  if (!config_fake.present)
    return False;
  config->ptr = &config_fake;
  return True;
}
Bool FakeCloseConfig(RimeConfig* config) {
  EXPECT_EQ(config->ptr, &config_fake);
  config->ptr = nullptr;
  ++config_fake.closed;
  return True;
}
Bool FakeBeginMap(RimeConfigIterator* iter, RimeConfig* config, const char*) {
  EXPECT_EQ(config->ptr, &config_fake);
  ++config_fake.begun;
  iter->map = &config_fake;
  iter->index = -1;
  return True;
}
Bool FakeNextConfig(RimeConfigIterator* iter) {
  ++config_fake.advanced;
  if (++iter->index != 0)
    return False;
  iter->key = "item";
  iter->path = "map/item";
  return True;
}
void FakeEndConfig(RimeConfigIterator* iter) {
  EXPECT_EQ(iter->map, &config_fake);
  ++config_fake.ended;
  iter->map = nullptr;
}

TEST(EngineBridge, ConfigOwnershipAndVisitorException) {
  RimeApi api = *rime_get_api();
  api.config_open = FakeOpenConfig;
  api.config_close = FakeCloseConfig;
  api.config_begin_map = FakeBeginMap;
  api.config_next = FakeNextConfig;
  api.config_end = FakeEndConfig;
  EnginePtr engine{weasel_engine_new(&api), weasel_engine_free};
  ASSERT_NE(engine, nullptr);
  config_fake = {};
  {
    auto config = weasel::engine::OpenConfig(engine.get(), "fixture");
    ASSERT_NE(config, nullptr);
    EXPECT_EQ(config_fake.opened, 1);
    EXPECT_EQ(config_fake.closed, 0);
    EXPECT_THROW(weasel::engine::ForEachEntry(
                     config.get(), "map", false,
                     [](const char* key, const char* path) {
                       EXPECT_STREQ(key, "item");
                       EXPECT_STREQ(path, "map/item");
                       // Rust copied entries and finished the iterator before
                       // calling us.
                       EXPECT_EQ(config_fake.ended, 1);
                       throw std::runtime_error("config visitor");
                     }),
                 std::runtime_error);
    EXPECT_EQ(config_fake.begun, 1);
    EXPECT_EQ(config_fake.ended, 1);
    EXPECT_EQ(config_fake.closed, 0);
  }
  EXPECT_EQ(config_fake.closed, 1);
  config_fake.present = false;
  EXPECT_FALSE(weasel::engine::OpenConfig(engine.get(), "absent"));
  EXPECT_EQ(config_fake.opened, 2);
  EXPECT_EQ(config_fake.closed, 1);
}

// No librime work in this benchmark: measure only dispatch overhead in the
// latency-sensitive path, rather than dictionary lookup or candidate rendering.
volatile int observed = 0;
Bool FakeKey(RimeSessionId, int code, int mask) {
  observed = code ^ mask;
  return True;
}

TEST(EngineBridge, RejectsMissingOrTruncatedApiAndMeasuresDispatch) {
  RimeApi api = *rime_get_api();
  const int full_size = api.data_size;
  api.data_size = 0;
  EXPECT_EQ(weasel_engine_new(&api), nullptr);
  api.data_size = full_size;
  api.process_key = nullptr;
  EXPECT_EQ(weasel_engine_new(&api), nullptr);
  api.process_key = FakeKey;
  EnginePtr engine{weasel_engine_new(&api), weasel_engine_free};
  ASSERT_NE(engine, nullptr);
  constexpr int count = 1000000;
  auto bench = [&](auto&& call) {
    const auto begin = std::chrono::steady_clock::now();
    for (int i = 0; i < count; ++i)
      call(i);
    return std::chrono::duration<double, std::nano>(
               std::chrono::steady_clock::now() - begin)
               .count() /
           count;
  };
  double direct = 1e9, rust = 1e9;
  for (int repeat = 0; repeat < 5; ++repeat) {
    direct = std::min(direct, bench([&](int i) {
                        LegacyProcess(&api, 1, uint16_t(i), uint16_t(i >> 1));
                      }));
    rust = std::min(rust, bench([&](int i) {
                      weasel_engine_process_key(engine.get(), 1, uint16_t(i),
                                                uint16_t(i >> 1));
                    }));
  }
  std::cout << "Key dispatch minimum of five: native " << direct << " ns, Rust "
            << rust << " ns per call\n";
  EXPECT_EQ(observed, int(uint16_t(count - 1)) ^
                          ((uint16_t((count - 1) >> 1) & 0xff) |
                           ((uint16_t((count - 1) >> 1) & 0xff00) << 16)));
}
}  // namespace
