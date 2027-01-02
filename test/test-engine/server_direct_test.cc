#include <windows.h>
#include "../test-common/ipc/legacy_protocol.h"
#include <gtest/gtest.h>
#include <ipc/model.h>
#include <pipe_channel.h>
#include <weasel_engine_abi.h>
#include <weasel_ipc_server.h>
#include <weasel_server_runtime.h>
#include <wil/resource.h>
#include <array>
#include <chrono>
#include <cstdlib>
#include <memory>
#include <stdexcept>
#include <string>
#include <string_view>
#include <thread>
#include <vector>
#include "fixture.h"

import weasel.tsf.response_parser;
import weasel.tsf.ipc_client;

import weasel.engine.adapter;
import weasel.style.snapshot;
import weasel.system_theme;

namespace {
using namespace weasel;
using namespace weasel::test;

struct observed_effect {
  std::uint32_t command;
  std::uint32_t target;
  std::uint32_t effects;
  std::uint32_t active;
  bool ascii_mode = false;
  bool disabled = false;
};

enum class failure_phase { none, prepare, normalize, finish, acknowledge };

struct effect_context {
  const WeaselEngine* engine;
  WeaselSessionRegistry* registry;
  std::vector<observed_effect> events;
  std::vector<std::string> lifecycle;
  bool blocked = false;
  unsigned probes = 0;
  std::uint32_t active_at_finish = 0;
  std::string normalized_app;
  ui_style style{};
  failure_phase failure = failure_phase::none;
  std::uint32_t last_attempt{};
  HANDLE finish_ready = nullptr;
  HANDLE finish_release = nullptr;
  HANDLE environment_entered = nullptr;
  HANDLE environment_release = nullptr;
};

bool append_response(effect_context& context,
                     std::uint32_t target,
                     void* reply) {
  std::wstring header, body;
  return engine::build_response(context.engine, context.registry, target,
                                style_data::capture_style(context.style),
                                header, body) &&
         weasel_pipe_append_reply(reply, header.data(), header.size()) == 0 &&
         weasel_pipe_append_reply(reply, body.data(), body.size()) == 0;
}

int record_effect(void* raw,
                  const weasel_native_request* request,
                  std::uint32_t target,
                  std::uint32_t effects,
                  int) noexcept {
  try {
    auto& context = *static_cast<effect_context*>(raw);
    context.events.push_back(
        {request->command_id, target, effects,
         engine::get_active_session(context.registry),
         engine::get_option(context.engine,
                            engine::lookup_session(context.registry, target),
                            "ascii_mode") != 0,
         engine::service_state(context.engine) != WeaselServiceState::Ready});
    return !engine::has_effect(effects, engine::dispatch_effect::respond) ||
           append_response(context, target, request->reply);
  } catch (...) {
    return 0;
  }
}

template <const char* Name>
int record_native(void* raw) noexcept {
  try {
    static_cast<effect_context*>(raw)->lifecycle.emplace_back(Name);
    return 1;
  } catch (...) {
    return 0;
  }
}

inline constexpr char move_name[] = "move";
inline constexpr char base_name[] = "base";
inline constexpr char hide_name[] = "hide";
inline constexpr char clear_name[] = "clear";
inline constexpr char warmup_name[] = "warmup";

int record_move(void* raw,
                const weasel_native_request*,
                std::uint32_t* output) noexcept {
  *output = 0;
  return record_native<move_name>(raw);
}

int prepare_client(void* raw, std::uint32_t id, int* inline_preedit) noexcept {
  try {
    auto& context = *static_cast<effect_context*>(raw);
    if (!engine::lookup_session(context.registry, id))
      return 0;
    context.lifecycle.emplace_back("prepare");
    context.last_attempt = id;
    if (context.failure == failure_phase::prepare)
      return 0;
    *inline_preedit = 1;
    return 1;
  } catch (...) {
    return 0;
  }
}

int normalize_client(void* raw,
                     const wchar_t* text,
                     std::size_t length,
                     char* output,
                     std::size_t capacity,
                     std::size_t* written) noexcept {
  auto& context = *static_cast<effect_context*>(raw);
  try {
    context.lifecycle.emplace_back("normalize");
    if (context.failure == failure_phase::normalize)
      return 0;
    if (length > capacity)
      return 0;
    // Test metadata is ASCII, independent of the host CRT locale.
    for (std::size_t index = 0; index < length; ++index) {
      const auto unit = text[index];
      if (unit > 0x7f)
        return 0;
      output[index] = static_cast<char>(
          unit >= L'A' && unit <= L'Z' ? unit + (L'a' - L'A') : unit);
    }
    *written = length;
    context.normalized_app.assign(output, length);
    return 1;
  } catch (...) {
    return 0;
  }
}

int finish_client(void* raw, std::uint32_t id, void* reply) noexcept {
  try {
    auto& context = *static_cast<effect_context*>(raw);
    context.lifecycle.emplace_back("finish");
    context.active_at_finish = engine::get_active_session(context.registry);
    const auto session = engine::lookup_session(context.registry, id);
    if (!session || context.failure == failure_phase::finish)
      return 0;
    const auto appended = append_response(context, id, reply);
    if (context.failure == failure_phase::acknowledge) {
      ::SetEvent(context.finish_ready);
      if (::WaitForSingleObject(context.finish_release, 3000) != WAIT_OBJECT_0)
        return 0;
    }
    return appended;
  } catch (...) {
    return 0;
  }
}

int query_environment(void* raw, weasel_service_environment* output) noexcept {
  auto& context = *static_cast<effect_context*>(raw);
  ++context.probes;
  if (context.environment_entered) {
    ::SetEvent(context.environment_entered);
    if (::WaitForSingleObject(context.environment_release, 3000) !=
        WAIT_OBJECT_0)
      return 0;
  }
  // Enable actual rendering of the test config once the deployer releases.
  *output = {context.blocked, 1, 0};
  return 1;
}

int apply_base(void* raw,
               const WeaselConfig* config,
               WeaselStyleLayer,
               const char*) noexcept {
  if (!config || !config->exists())
    return 0;
  // Borrowed renderer views use the same typed bridge as owned configs.
  const auto point = config->integer(engine::config_key("style/font_point"));
  if (!point.found || point.value != 19)
    return 0;
  return record_native<base_name>(raw);
}

bool wait_for_pipe(const std::wstring& name) {
  for (int attempt = 0; attempt < 200; ++attempt) {
    if (::WaitNamedPipeW(name.c_str(), 20))
      return true;
    std::this_thread::sleep_for(std::chrono::milliseconds(10));
  }
  return false;
}

struct client_response {
  std::wstring commit;
  ipc_context context;
  ipc_status status;
  ipc_config config;
  ui_style style;
};

bool read_response(PipeChannel<PipeMessage>& channel, client_response& value) {
  response_parser parser(&value.commit, &value.context, &value.status,
                         &value.config, &value.style);
  const response_handler read = [&](LPWSTR text, DWORD length) {
    return parser(text, length);
  };
  return channel.HandleResponseData(read);
}

TEST_F(EngineFixture, ServerDispatchesDirectlyToRealEngine) {
  std::ofstream(root / "shared/weasel.yaml") << R"yaml(config_version: '1.0'
app_options:
  example.exe:
    ascii_mode: true
style:
  font_point: 19
)yaml";
  const auto shared = Utf8(root / "shared");
  const auto user = Utf8(root / "user");
  const auto log = Utf8(root / "log");
  const WeaselRuntimeTraits traits{shared.c_str(),
                                   user.c_str(),
                                   nullptr,
                                   "Weasel direct IPC test",
                                   "weasel-test",
                                   "1.0",
                                   "rime.weasel.direct.test",
                                   log.c_str()};
  auto runtime = create_server_runtime();
  const auto view = weasel_server_prepare_engine(&*runtime, &traits, 42);
  ASSERT_TRUE(view.engine && view.registry && view.policy && view.presentation);
  ASSERT_FALSE(weasel_server_prepare_engine(&*runtime, &traits, 42).engine);
  {
    const auto missing = open_frontend_config(*view.engine);
    EXPECT_FALSE(missing->exists());
    EXPECT_FALSE(missing->integer(engine::config_key("any")).found);
  }

  auto state = WeaselServiceState::Stopped;
  auto start = [&] {
    return engine::start_service(
        view.engine, view.registry, view.policy, view.presentation,
        {false, false, false, false}, state, [](auto, auto, auto) {});
  };
  const auto first_start = start();
  ASSERT_TRUE(first_start.maintenance_completed);
  ASSERT_EQ(first_start.state, WeaselServiceState::Ready);
  std::filesystem::create_directories(root / "user/build");
  std::filesystem::copy_file(root / "shared/weasel.yaml",
                             root / "user/build/weasel.yaml",
                             std::filesystem::copy_options::overwrite_existing);
  ASSERT_EQ(start().state, WeaselServiceState::Ready);
  // The Rust-owned configuration is borrowed only until this scope ends.
  {
    const auto config = open_frontend_config(*view.engine);
    ASSERT_TRUE(config->exists());
    const auto font = config->integer(engine::config_key("style/font_point"));
    EXPECT_TRUE(font.found);
    EXPECT_EQ(font.value, 19);
    const auto ascii = config->boolean(
        engine::config_key("app_options/example.exe/ascii_mode"));
    EXPECT_TRUE(ascii.found);
    EXPECT_EQ(ascii.value, 1);
    EXPECT_FALSE(config->integer(engine::config_key("absent")).found);
    EXPECT_FALSE(config->integer({}).found);
    const auto text = config->string(engine::config_key("config_version"));
    EXPECT_TRUE(text.found);
    EXPECT_EQ(std::string(text.value.data(), text.value.size()), "1.0");
    EXPECT_FALSE(config->string(engine::config_key("absent")).found);
    EXPECT_FALSE(config->string({}).found);
    // A native callback exception must return through the Rust boundary
    // before rethrowing, and the live config remains usable afterwards.
    EXPECT_THROW(
        engine::base_style(view.presentation, &*config, false,
                           [](auto, auto, auto) {
                             throw std::runtime_error("native style visitor");
                           }),
        std::runtime_error);
    EXPECT_EQ(config->integer(engine::config_key("style/font_point")).value,
              19);
  }
  // Actual frontend reload path: the legacy file has no Rabbit settings.
  // Resolve the same dark preset twice as the system palette changes.
  constexpr auto rabbit_yaml = R"yaml(config_version: '1.0'
rabbit_config_version: '1'
app_options:
  example.exe:
    ascii_mode: true
style:
  font_point: 19
  color_scheme: rabbit_light
  color_scheme_dark: rabbit_dark
  layout:
    reserve_mark_space: true
preset_color_schemes:
  rabbit_light:
    hilited_mark_color: system.accent
  rabbit_dark:
    hilited_mark_color: system.accent_light2
)yaml";
  // The effective frontend now requires a source as well as a compiled
  // overlay. A compiled file alone is deliberately treated as stale.
  std::ofstream(root / "shared/rabbit.yaml") << rabbit_yaml;
  // Explicitly reload the source snapshot: editing a derived build file is
  // no longer how the frontend updates. The native style assertions below
  // remain the unchanged comparison oracle.
  ASSERT_TRUE(reload_frontend_config_for_fixture(*view.engine));
  {
    constexpr unsigned int first_accent = 0xffd0b010;
    constexpr unsigned int second_accent = 0xff8040f0;
    system_theme::palette colors{};
    colors[2] = first_accent;
    system_theme::scoped_palette_override override_palette(colors);
    ui_style style{};
    const auto reload = [&] {
      const auto config = open_frontend_config(*view.engine);
      ASSERT_TRUE(config->exists());
      engine::base_style(
          view.presentation, &*config, true,
          [&](const WeaselConfig* layer, WeaselStyleLayer kind,
              const char* name) {
            const bool base = kind == WeaselStyleLayer::Base;
            ASSERT_TRUE(style_data::resolve_ui_style(
                engine::style_reader(layer), style, base, name, !base));
          });
    };
    reload();
    EXPECT_TRUE(style.reserve_mark_space);
    EXPECT_EQ(static_cast<unsigned int>(style.hilited_mark_color),
              first_accent);
    colors[2] = second_accent;
    override_palette.update(colors);
    reload();
    EXPECT_TRUE(style.reserve_mark_space);
    EXPECT_EQ(static_cast<unsigned int>(style.hilited_mark_color),
              second_accent);
  }

  effect_context context{view.engine, view.registry, {}};
  context.style.preedit_type = ui_style::preedit_mode::composition;
  context.style.font_point = 19;
  context.style.inline_preedit = true;
  weasel_server_callbacks callbacks{};
  // Only native rendering effects are supplied; there is no fallback
  // command handler in this real engine test.
  callbacks.ui = {
      .session_effects = record_effect,
      .hide_candidates = record_native<hide_name>,
      .move_candidates = record_move,
      .prepare_session = prepare_client,
      .normalize_app = normalize_client,
      .finish_session = finish_client,
      .clear_styles = record_native<clear_name>,
      .service_environment = query_environment,
      .apply_base_layer = apply_base,
      .warmup_base_style = record_native<warmup_name>,
  };
  const weasel_server_options options{0, 40013, 40014};
  const auto pipe = L"\\\\.\\pipe\\WeaselDirectEngineTest-" +
                    std::to_wstring(::GetCurrentProcessId());
  wil::unique_handle finished(::CreateEventW(nullptr, TRUE, FALSE, nullptr));
  ASSERT_TRUE(finished);
  std::jthread watchdog([&] {
    if (::WaitForSingleObject(finished.get(), 30000) != WAIT_OBJECT_0)
      std::abort();
  });
  auto signal = wil::scope_exit([&] { ::SetEvent(finished.get()); });
  auto stop = wil::scope_exit([&] { stop_server_runtime(*runtime); });
  auto begin_pipe = [&] {
    return weasel_server_start(&*runtime, pipe.data(), pipe.size(), &callbacks,
                               options, &context);
  };
  auto send = [](PipeChannel<PipeMessage>& channel, WEASEL_IPC_COMMAND command,
                 DWORD parameter = 0, DWORD id = 0) {
    PipeMessage message{command, parameter, id};
    return channel.Transact(message);
  };
  auto incomplete = callbacks;
  incomplete.ui.normalize_app = nullptr;
  EXPECT_EQ(weasel_server_start(&*runtime, pipe.data(), pipe.size(),
                                &incomplete, options, &context),
            ERROR_INVALID_PARAMETER);
  auto invalid_options = options;
  invalid_options.ascii_disable = invalid_options.ascii_enable;
  EXPECT_EQ(weasel_server_start(&*runtime, pipe.data(), pipe.size(), &callbacks,
                                invalid_options, &context),
            ERROR_INVALID_PARAMETER);
  std::uint32_t id{};
  ASSERT_EQ(begin_pipe(), 0u);
  ASSERT_TRUE(wait_for_pipe(pipe));
  {
    PipeChannel<PipeMessage> channel(pipe);
    ASSERT_TRUE(channel.Connect());
    id = send(channel, WEASEL_IPC_START_SESSION);
    ASSERT_NE(id, 0u);
    client_response initial;
    ASSERT_TRUE(read_response(channel, initial));
    EXPECT_EQ(initial.style.font_point, 19);
    EXPECT_EQ(send(channel, WEASEL_IPC_ECHO, 0, id), id);
    EXPECT_EQ(send(channel, WEASEL_IPC_FOCUS_OUT, 0, id), 0u);
    EXPECT_EQ(send(channel, WEASEL_IPC_FOCUS_IN, 0, id), 0u);
    for (const auto key : {'y', 'i'}) {
      EXPECT_EQ(send(channel, WEASEL_IPC_PROCESS_KEY_EVENT, key, id), 1u);
      client_response parsed;
      ASSERT_TRUE(read_response(channel, parsed));
      if (key == 'i') {
        EXPECT_EQ(parsed.context.preedit.str, L"yi");
        ASSERT_GE(parsed.context.cinfo.candies.size(), 2u);
        EXPECT_EQ(parsed.context.cinfo.candies[0].str, L"一");
      }
    }
    for (const auto [command, param] :
         {std::pair{WEASEL_IPC_HIGHLIGHT_CANDIDATE_ON_CURRENT_PAGE, 1u},
          std::pair{WEASEL_IPC_CHANGE_PAGE, 0u},
          std::pair{WEASEL_IPC_CHANGE_PAGE, 1u}}) {
      EXPECT_EQ(send(channel, command, param, id), 0u);
      client_response parsed;
      ASSERT_TRUE(read_response(channel, parsed));
      EXPECT_FALSE(parsed.context.cinfo.candies.empty());
    }
    EXPECT_EQ(send(channel, WEASEL_IPC_SELECT_CANDIDATE_ON_CURRENT_PAGE, 0, id),
              0u);
    EXPECT_EQ(send(channel, WEASEL_IPC_PROCESS_KEY_EVENT, 'n', id), 1u);
    client_response committed;
    ASSERT_TRUE(read_response(channel, committed));
    EXPECT_FALSE(committed.commit.empty());
    EXPECT_EQ(send(channel, WEASEL_IPC_PROCESS_KEY_EVENT, 'i', id), 1u);
    client_response typed;
    ASSERT_TRUE(read_response(channel, typed));
    EXPECT_EQ(send(channel, WEASEL_IPC_COMMIT_COMPOSITION, 0, id), 0u);
    EXPECT_EQ(send(channel, WEASEL_IPC_PROCESS_KEY_EVENT, 'y', id), 1u);
    client_response again;
    ASSERT_TRUE(read_response(channel, again));
    EXPECT_EQ(send(channel, WEASEL_IPC_CLEAR_COMPOSITION, 0, id), 0u);
    // Exercise real Rime candidates and committed text through the Rust server
    // and the native UTF-16 response parser. Compare every code unit, including
    // variation selectors, supplementary ideographs and combining sequences.
    for (const auto& [code, expected] :
         std::array<std::pair<std::string_view, std::wstring_view>, 10>{
             {{"shujia", L"\U0001f4d6"},
              {"zzhan", L"\U00020000"},
              {"zzvs", L"\u2600\ufe0f"},
              {"zztext", L"\u2600\ufe0e"},
              {"zzzwj", L"\U0001f469\u200d\U0001f4bb"},
              {"zzskin", L"\U0001f44d\U0001f3fd"},
              {"zzflag", L"\U0001f1e8\U0001f1f3"},
              {"zzkey", L"1\ufe0f\u20e3"},
              {"zzcomb", L"e\u0301"},
              {"zzivs", L"\u845b\U000E0100"}}}) {
      SCOPED_TRACE(code);
      client_response parsed;
      for (const auto key : code) {
        EXPECT_EQ(send(channel, WEASEL_IPC_PROCESS_KEY_EVENT, key, id), 1u);
        parsed = {};
        ASSERT_TRUE(read_response(channel, parsed));
      }
      ASSERT_FALSE(parsed.context.cinfo.candies.empty());
      EXPECT_EQ(parsed.context.cinfo.candies.front().str, expected);
      EXPECT_EQ(send(channel, WEASEL_IPC_PROCESS_KEY_EVENT, ' ', id), 1u);
      client_response result;
      ASSERT_TRUE(read_response(channel, result));
      EXPECT_EQ(result.commit, expected);
      EXPECT_FALSE(result.status.composing);
      EXPECT_EQ(send(channel, WEASEL_IPC_CLEAR_COMPOSITION, 0, id), 0u);

      // A confirmed candidate followed by unconverted
      // input must also survive the live preedit, not just the final commit.
      const auto continued = std::string(code) + "a";
      for (const auto key : continued) {
        ASSERT_EQ(send(channel, WEASEL_IPC_PROCESS_KEY_EVENT, key, id), 1u);
        parsed = {};
        ASSERT_TRUE(read_response(channel, parsed));
      }
      size_t selection = 0;
      while (selection < parsed.context.cinfo.candies.size() &&
             parsed.context.cinfo.candies[selection].str != expected)
        ++selection;
      ASSERT_LT(selection, parsed.context.cinfo.candies.size());
      ASSERT_EQ(send(channel, WEASEL_IPC_PROCESS_KEY_EVENT,
                     static_cast<DWORD>('1' + selection), id),
                1u);
      client_response partial;
      ASSERT_TRUE(read_response(channel, partial));
      EXPECT_TRUE(partial.status.composing);
      EXPECT_TRUE(partial.commit.empty());
      const auto prefix = std::wstring(expected);
      EXPECT_EQ(partial.context.preedit.str, prefix + L"a");
      ASSERT_EQ(partial.context.preedit.attributes.size(), 1u);
      const auto units = static_cast<int>(expected.size());
      EXPECT_EQ(partial.context.preedit.attributes.front().range.start, units);
      EXPECT_EQ(partial.context.preedit.attributes.front().range.end,
                units + 1);
      EXPECT_EQ(partial.context.preedit.attributes.front().range.cursor,
                units + 1);
      ASSERT_EQ(send(channel, WEASEL_IPC_PROCESS_KEY_EVENT, ' ', id), 1u);
      client_response final_text;
      ASSERT_TRUE(read_response(channel, final_text));
      EXPECT_EQ(final_text.commit, prefix + L"\u554a");
      EXPECT_FALSE(final_text.status.composing);
      EXPECT_EQ(send(channel, WEASEL_IPC_CLEAR_COMPOSITION, 0, id), 0u);

      // Replay the host-termination recovery: the application keeps the
      // existing preedit, while the frontend cancels the engine composition.
      // A new key must never recommit the previously selected prefix.
      for (const auto key : continued) {
        ASSERT_EQ(send(channel, WEASEL_IPC_PROCESS_KEY_EVENT, key, id), 1u);
        parsed = {};
        ASSERT_TRUE(read_response(channel, parsed));
      }
      selection = 0;
      while (selection < parsed.context.cinfo.candies.size() &&
             parsed.context.cinfo.candies[selection].str != expected)
        ++selection;
      ASSERT_LT(selection, parsed.context.cinfo.candies.size());
      ASSERT_EQ(send(channel, WEASEL_IPC_PROCESS_KEY_EVENT,
                     static_cast<DWORD>('1' + selection), id),
                1u);
      partial = {};
      ASSERT_TRUE(read_response(channel, partial));
      ASSERT_EQ(partial.context.preedit.str, prefix + L"a");
      EXPECT_EQ(send(channel, WEASEL_IPC_CLEAR_COMPOSITION, 0, id), 0u);
      EXPECT_EQ(send(channel, WEASEL_IPC_PROCESS_KEY_EVENT, 'a', id), 1u);
      client_response fresh;
      ASSERT_TRUE(read_response(channel, fresh));
      EXPECT_TRUE(fresh.status.composing);
      EXPECT_EQ(fresh.context.preedit.str, L"a");
      EXPECT_TRUE(fresh.commit.empty());
      ASSERT_EQ(send(channel, WEASEL_IPC_PROCESS_KEY_EVENT, ' ', id), 1u);
      client_response fresh_commit;
      ASSERT_TRUE(read_response(channel, fresh_commit));
      EXPECT_EQ(fresh_commit.commit, L"\u554a");
      EXPECT_FALSE(fresh_commit.status.composing);
    }
    EXPECT_EQ(send(channel, WEASEL_IPC_TRAY_COMMAND, 40013u), 1u);
    EXPECT_EQ(send(channel, WEASEL_IPC_TRAY_COMMAND, 0xabcd0000u | 40014u), 1u);
    EXPECT_EQ(send(channel, WEASEL_IPC_UPDATE_INPUT_POS, 0x00002001, id), 0u);
    EXPECT_EQ(stop_server_runtime(*runtime), 0u);
  }
  ASSERT_GE(context.events.size(), 2u);
  EXPECT_EQ(context.events.front().command, WEASEL_IPC_FOCUS_IN);
  EXPECT_EQ(context.events.front().active, 0u);
  EXPECT_EQ(context.events[1].active, id);
  for (const auto& event : context.events)
    EXPECT_EQ(
        event.effects & engine::effect_bits(engine::dispatch_effect::activate),
        0u);
  std::vector<bool> ascii;
  for (const auto& event : context.events)
    if (event.command == WEASEL_IPC_TRAY_COMMAND)
      ascii.push_back(event.ascii_mode);
  EXPECT_EQ(ascii, (std::vector<bool>{true, false}));

  context.blocked = true;
  ASSERT_EQ(begin_pipe(), 0u);
  ASSERT_TRUE(wait_for_pipe(pipe));
  {
    PipeChannel<PipeMessage> channel(pipe);
    ASSERT_TRUE(channel.Connect());
    EXPECT_EQ(send(channel, WEASEL_IPC_START_MAINTENANCE), 0u);
    wil::unique_handle entered(::CreateEventW(nullptr, TRUE, FALSE, nullptr));
    wil::unique_handle release(::CreateEventW(nullptr, TRUE, FALSE, nullptr));
    ASSERT_TRUE(entered && release);
    context.environment_entered = entered.get();
    context.environment_release = release.get();
    // Simulate a blocked native environment/maintenance operation while the
    // real server owns the engine. Other TSF connections must get immediate
    // header-only negative acknowledgements without touching that engine.
    std::jthread resume([&] {
      try {
        PipeChannel<PipeMessage> control(pipe, 64 * 1024, 3500);
        EXPECT_EQ(send(control, WEASEL_IPC_END_MAINTENANCE), 0u);
      } catch (DWORD error) {
        ADD_FAILURE() << "Maintenance control failed: " << error;
      }
    });
    auto unblock = wil::scope_exit([&] { ::SetEvent(release.get()); });
    ASSERT_EQ(::WaitForSingleObject(entered.get(), 2000), WAIT_OBJECT_0);
    const auto started = std::chrono::steady_clock::now();
    EXPECT_EQ(send(channel, WEASEL_IPC_ECHO, 0, id), 0u);
    EXPECT_EQ(send(channel, WEASEL_IPC_PROCESS_KEY_EVENT, 'y', id), 0u);
    EXPECT_EQ(send(channel, WEASEL_IPC_START_SESSION), 0u);
    EXPECT_LT(std::chrono::steady_clock::now() - started,
              std::chrono::milliseconds(400));
    ::SetEvent(release.get());
    resume.join();
    context.environment_entered = nullptr;
    context.environment_release = nullptr;
    EXPECT_EQ(send(channel, WEASEL_IPC_START_SESSION), 0u);
    EXPECT_EQ(send(channel, WEASEL_IPC_ECHO, 0, id), 0u);
    EXPECT_EQ(send(channel, WEASEL_IPC_PROCESS_KEY_EVENT, 'y', id), 0u);
    EXPECT_EQ(
        send(channel, WEASEL_IPC_HIGHLIGHT_CANDIDATE_ON_CURRENT_PAGE, 1, id),
        0u);
    client_response disabled;
    EXPECT_TRUE(read_response(channel, disabled));
    EXPECT_EQ(stop_server_runtime(*runtime), 0u);
  }
  EXPECT_EQ(engine::service_state(view.engine),
            WeaselServiceState::DeployerRunning);
  EXPECT_EQ(engine::lookup_session(view.registry, id), 0u);
  EXPECT_EQ(context.probes, 2u);

  // Simulate the reported cold cache rebuild in the disposable fixture.
  // The old engine has released its mappings and stopped; retain its build
  // directory outside the active user profile rather than deleting anything.
  ASSERT_TRUE(std::filesystem::is_directory(root / "user/build"));
  std::filesystem::rename(root / "user/build", root / "retired-build");
  ASSERT_FALSE(std::filesystem::exists(root / "user/build"));
  context.blocked = false;
  // Force actual incremental maintenance on the next resume, even if
  // this fixture runs within the same filesystem timestamp second.
  std::ofstream(root / "user/user.yaml") << "var:\n  last_build_time: 0\n";
  context.lifecycle.clear();
  const auto events_before_resume = context.events.size();
  std::uint32_t created{};
  ASSERT_EQ(begin_pipe(), 0u);
  ASSERT_TRUE(wait_for_pipe(pipe));
  {
    PipeChannel<PipeMessage> channel(pipe, 64 * 1024, 3500);
    ASSERT_TRUE(channel.Connect());
    EXPECT_EQ(send(channel, WEASEL_IPC_END_MAINTENANCE), 0u);
    channel
        << L"session.client_app=FIRST.EXE\nsession.client_app=EXAMPLE.EXE\n.\n";
    created = send(channel, WEASEL_IPC_START_SESSION);
    ASSERT_GT(created, id);
    client_response parsed;
    ASSERT_TRUE(read_response(channel, parsed));
    EXPECT_EQ(send(channel, WEASEL_IPC_ECHO, 0, created), created);
    EXPECT_EQ(stop_server_runtime(*runtime), 0u);
  }
  ASSERT_LT(events_before_resume, context.events.size());
  const auto& resumed = context.events[events_before_resume];
  EXPECT_EQ(resumed.command, WEASEL_IPC_END_MAINTENANCE);
  EXPECT_TRUE(
      engine::has_effect(resumed.effects, engine::dispatch_effect::refresh));
  EXPECT_FALSE(resumed.disabled);
  const auto yaml = root / "user/build/default.yaml";
  const auto binary = root / "user/build/default.config.bin";
  std::array<wchar_t, 16> delivery{};
  GetEnvironmentVariableW(L"WEASEL_LIBRIME_DELIVERY", delivery.data(),
                          static_cast<DWORD>(delivery.size()));
  if (std::wstring_view(delivery.data()) == L"nightly") {
    EXPECT_TRUE(std::filesystem::is_regular_file(binary));
    EXPECT_FALSE(std::filesystem::exists(yaml));
  } else if (std::wstring_view(delivery.data()) == L"stable") {
    EXPECT_TRUE(std::filesystem::is_regular_file(yaml));
    EXPECT_FALSE(std::filesystem::exists(binary));
  } else {
    EXPECT_NE(std::filesystem::is_regular_file(yaml),
              std::filesystem::is_regular_file(binary));
  }
  EXPECT_FALSE(std::filesystem::exists(root / "user/build/weasel.yaml"));
  EXPECT_TRUE(
      std::filesystem::is_regular_file(root / "user/build/rabbit.yaml"));
  EXPECT_EQ(context.normalized_app, "example.exe");
  EXPECT_EQ(context.active_at_finish, 0u);
  EXPECT_EQ(engine::get_active_session(view.registry), created);
  EXPECT_EQ(engine::service_state(view.engine), WeaselServiceState::Ready);
  const auto new_session = engine::lookup_session(view.registry, created);
  ASSERT_NE(new_session, 0u);
  EXPECT_TRUE(engine::get_option(view.engine, new_session, "inline_preedit"));
  EXPECT_FALSE(engine::get_option(view.engine, new_session, "soft_cursor"));
  ASSERT_GE(context.lifecycle.size(), 3u);
  EXPECT_EQ(context.lifecycle[context.lifecycle.size() - 3], "prepare");
  EXPECT_EQ(context.lifecycle[context.lifecycle.size() - 2], "normalize");
  EXPECT_EQ(context.lifecycle.back(), "finish");

  // A client never sees the ID when preparation, normalization, rendering or
  // the acknowledgement fails. Its logical session and style must be retired,
  // without clearing the previous client's active session.
  auto expect_rolled_back = [&] {
    ASSERT_GT(context.last_attempt, created);
    EXPECT_EQ(engine::lookup_session(view.registry, context.last_attempt), 0u);
    EXPECT_EQ(engine::get_active_session(view.registry), created);
    ASSERT_FALSE(context.events.empty());
    const auto& cleanup = context.events.back();
    EXPECT_EQ(cleanup.target, context.last_attempt);
    EXPECT_EQ(cleanup.effects,
              engine::effect_bits(engine::dispatch_effect::erase_style));
  };
  for (auto phase : {failure_phase::prepare, failure_phase::normalize,
                     failure_phase::finish}) {
    context.failure = phase;
    context.last_attempt = 0;
    ASSERT_EQ(begin_pipe(), 0u);
    ASSERT_TRUE(wait_for_pipe(pipe));
    {
      PipeChannel<PipeMessage> channel(pipe);
      ASSERT_TRUE(channel.Connect());
      channel << L"session.client_app=EXAMPLE.EXE\n.\n";
      EXPECT_THROW(send(channel, WEASEL_IPC_START_SESSION), DWORD);
      EXPECT_EQ(stop_server_runtime(*runtime), 0u);
    }
    expect_rolled_back();
  }
  {
    wil::unique_handle ready(::CreateEventW(nullptr, TRUE, FALSE, nullptr));
    wil::unique_handle release(::CreateEventW(nullptr, TRUE, FALSE, nullptr));
    ASSERT_TRUE(ready);
    ASSERT_TRUE(release);
    context.failure = failure_phase::acknowledge;
    context.finish_ready = ready.get();
    context.finish_release = release.get();
    context.last_attempt = 0;
    auto unblock = wil::scope_exit([&] { ::SetEvent(release.get()); });
    ASSERT_EQ(begin_pipe(), 0u);
    // Ensure the borrowed native events remain alive until the listener joins.
    auto join = wil::scope_exit([&] {
      ::SetEvent(release.get());
      stop_server_runtime(*runtime);
    });
    ASSERT_TRUE(wait_for_pipe(pipe));
    PipeChannel<PipeMessage> channel(pipe);
    ASSERT_TRUE(channel.Connect());
    PipeMessage request{WEASEL_IPC_START_SESSION, 0, 0};
    channel.Send(request);
    ASSERT_EQ(::WaitForSingleObject(ready.get(), 3000), WAIT_OBJECT_0);
    channel.Disconnect();
    ::SetEvent(release.get());
    EXPECT_EQ(stop_server_runtime(*runtime), 0u);
    expect_rolled_back();
  }
  context.failure = failure_phase::none;

  const auto probes = context.probes;
  ASSERT_EQ(begin_pipe(), 0u);
  ASSERT_TRUE(wait_for_pipe(pipe));
  {
    PipeChannel<PipeMessage> channel(pipe);
    ASSERT_TRUE(channel.Connect());
    EXPECT_EQ(send(channel, WEASEL_IPC_END_SESSION, 0, created), 0u);
    EXPECT_EQ(send(channel, WEASEL_IPC_ECHO, 0, created), 0u);
    EXPECT_EQ(send(channel, WEASEL_IPC_END_MAINTENANCE), 0u);
    EXPECT_NE(send(channel, WEASEL_IPC_START_SESSION), 0u);
    client_response parsed;
    ASSERT_TRUE(read_response(channel, parsed));
    EXPECT_EQ(stop_server_runtime(*runtime), 0u);
  }
  EXPECT_EQ(context.probes, probes);
  EXPECT_EQ(engine::lookup_session(view.registry, created), 0u);

  // Runtime owns a live session. Dropping it must free the process-global
  // engine.
  stop.release();
  runtime = create_server_runtime();
  const auto next = weasel_server_prepare_engine(&*runtime, &traits, 42);
  ASSERT_TRUE(next.engine);
  EXPECT_EQ(engine::get_active_session(next.registry), 0u);
  EXPECT_EQ(engine::service_state(next.engine), WeaselServiceState::Stopped);
}
}  // namespace
