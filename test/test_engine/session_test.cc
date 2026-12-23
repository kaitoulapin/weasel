#include <gtest/gtest.h>
#define NOMINMAX
#include <windows.h>
#include <weasel_engine.h>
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
  std::string commit;
  std::string preedit;
  std::vector<std::string> candidates;
  int cursor = 0;
  int highlight = 0;
  int page = 0;
  bool last_page = false;
  bool ascii = false;
  bool composing = false;
  bool operator==(const Snapshot&) const = default;
};

Snapshot Read(RimeApi* api, RimeSessionId id) {
  Snapshot result;
  RIME_STRUCT(RimeCommit, commit);
  if (api->get_commit(id, &commit)) {
    if (commit.text)
      result.commit = commit.text;
    api->free_commit(&commit);
  }
  RIME_STRUCT(RimeContext, context);
  if (api->get_context(id, &context)) {
    if (context.composition.preedit)
      result.preedit = context.composition.preedit;
    result.cursor = context.composition.cursor_pos;
    result.highlight = context.menu.highlighted_candidate_index;
    result.page = context.menu.page_no;
    result.last_page = !!context.menu.is_last_page;
    for (int i = 0; i < context.menu.num_candidates; ++i) {
      const auto& candidate = context.menu.candidates[i];
      result.candidates.emplace_back(candidate.text ? candidate.text : "");
    }
    api->free_context(&context);
  }
  RIME_STRUCT(RimeStatus, status);
  if (api->get_status(id, &status)) {
    result.ascii = !!status.is_ascii_mode;
    result.composing = !!status.is_composing;
    api->free_status(&status);
  }
  return result;
}

class EngineParity : public testing::Test {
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
    std::error_code error;
    if (!root.empty())
      std::filesystem::remove_all(root, error);
  }

  void Key(uint16_t code, uint16_t mask = 0) {
    SCOPED_TRACE(testing::Message() << code << ":" << mask);
    EXPECT_EQ(LegacyProcess(api, legacy, code, mask),
              !!weasel_engine_process_key(engine.get(), migrated, code, mask));
    EXPECT_EQ(Read(api, legacy), Read(api, migrated));
  }

  void InputYi() {
    Key('y');
    Key('i');
    ASSERT_GE(Read(api, migrated).candidates.size(), 2u);
  }

  RimeApi* api = nullptr;
  EnginePtr engine{nullptr, weasel_engine_free};
  RimeSessionId legacy = 0;
  RimeSessionId migrated = 0;
  bool initialized = false;
  std::filesystem::path root;
};

TEST_F(EngineParity, KeysCandidatesCommitAndClear) {
  InputYi();
  EXPECT_EQ(!!api->highlight_candidate_on_current_page(legacy, 1),
            !!weasel_engine_highlight(engine.get(), migrated, 1));
  EXPECT_EQ(Read(api, legacy), Read(api, migrated));
  EXPECT_EQ(!!api->change_page(legacy, False),
            !!weasel_engine_change_page(engine.get(), migrated, False));
  EXPECT_EQ(Read(api, legacy), Read(api, migrated));
  EXPECT_EQ(!!api->change_page(legacy, True),
            !!weasel_engine_change_page(engine.get(), migrated, True));
  EXPECT_EQ(Read(api, legacy), Read(api, migrated));
  EXPECT_EQ(!!api->select_candidate_on_current_page(legacy, 0),
            !!weasel_engine_select(engine.get(), migrated, 0));
  const auto a = Read(api, legacy);
  const auto b = Read(api, migrated);
  EXPECT_EQ(a, b);
  EXPECT_FALSE(b.commit.empty());
  InputYi();
  EXPECT_EQ(!!api->commit_composition(legacy),
            !!weasel_engine_commit(engine.get(), migrated));
  EXPECT_EQ(Read(api, legacy), Read(api, migrated));
  InputYi();
  api->clear_composition(legacy);
  weasel_engine_clear(engine.get(), migrated);
  EXPECT_EQ(Read(api, legacy), Read(api, migrated));
  EXPECT_FALSE(Read(api, migrated).composing);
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
  EXPECT_EQ(Read(api, legacy), Read(api, migrated));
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
