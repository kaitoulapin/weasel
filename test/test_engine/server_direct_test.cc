#include <windows.h>
#include <gtest/gtest.h>
#include <WeaselIPC.h>
#include <PipeChannel.h>
#include <weasel_engine_dispatch.h>
#include <weasel_engine_config.h>
#include <weasel_engine_runtime.h>
#include <weasel_engine_service.h>
#include <weasel_ipc_server.h>
#include <weasel_server_runtime.h>
#include <wil/resource.h>
#include <chrono>
#include <cstdlib>
#include <memory>
#include <string>
#include <thread>
#include <vector>
#include "fixture.h"

namespace {
using namespace weasel;
using namespace weasel::test;

struct observed_effect {
  std::uint32_t command;
  std::uint32_t target;
  std::uint32_t effects;
  std::uint32_t active;
  std::string preedit;
  bool ascii_mode = false;
};

struct effect_context {
  const WeaselEngine* engine;
  WeaselSessionRegistry* registry;
  std::vector<observed_effect> events;
  std::vector<std::string> lifecycle;
  bool blocked = false;
  unsigned probes = 0;
  std::uint32_t active_at_finish = 0;
};

int record_effect(void* raw,
                  const weasel_native_request* request,
                  std::uint32_t target,
                  std::uint32_t effects,
                  int) noexcept {
  try {
    auto& context = *static_cast<effect_context*>(raw);
    observed_effect event{request->command_id,
                          target,
                          effects,
                          weasel_sessions_active(context.registry),
                          {}};
    engine::WithContext(context.engine,
                        weasel_sessions_lookup(context.registry, target),
                        [&](const auto& view) {
                          event.preedit = view.preedit ? view.preedit : "";
                        });
    event.ascii_mode =
        weasel_engine_option(context.engine,
                             weasel_sessions_lookup(context.registry, target),
                             "ascii_mode") != 0;
    // The native callback may mutate registry state through its existing ABI.
    // The Rust dispatch borrow must have ended before this callback.
    weasel_sessions_set_synced(context.registry, target, true);
    context.events.push_back(std::move(event));
    if (effects & WeaselDispatchEffect::Respond) {
      constexpr std::wstring_view marker = L"response";
      return weasel_pipe_append_reply(request->reply, marker.data(),
                                      marker.size()) == 0;
    }
    return 1;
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
    if (!weasel_sessions_lookup(context.registry, id))
      return 0;
    context.lifecycle.emplace_back("prepare");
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
    return 1;
  } catch (...) {
    return 0;
  }
}

int finish_client(void* raw, std::uint32_t id, void* reply) noexcept {
  try {
    auto& context = *static_cast<effect_context*>(raw);
    context.lifecycle.emplace_back("finish");
    context.active_at_finish = weasel_sessions_active(context.registry);
    const auto session = weasel_sessions_lookup(context.registry, id);
    if (!session)
      return 0;
    constexpr std::wstring_view marker = L"created";
    return weasel_pipe_append_reply(reply, marker.data(), marker.size()) == 0;
  } catch (...) {
    return 0;
  }
}

int query_environment(void* raw, weasel_service_environment* output) noexcept {
  auto& context = *static_cast<effect_context*>(raw);
  ++context.probes;
  // Enable actual rendering of the test config once the deployer releases.
  *output = {context.blocked, 1, 0};
  return 1;
}

int apply_base(void* raw,
               const WeaselConfig* config,
               WeaselStyleLayer,
               const char*) noexcept {
  if (!config)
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
  std::unique_ptr<weasel_server_runtime, decltype(&weasel_server_runtime_free)>
      runtime(weasel_server_runtime_create(), weasel_server_runtime_free);
  ASSERT_TRUE(runtime);
  const auto view = weasel_server_prepare_engine(runtime.get(), &traits, 42);
  ASSERT_TRUE(view.engine);
  ASSERT_TRUE(view.registry);
  ASSERT_TRUE(view.policy);
  ASSERT_TRUE(view.presentation);
  EXPECT_FALSE(weasel_server_prepare_engine(runtime.get(), &traits, 42).engine);
  auto state = WeaselServiceState::Stopped;
  auto start = [&] {
    return engine::StartService(view.engine, view.registry, view.policy,
                                view.presentation, {false, false, false, false},
                                state, [](auto, auto, auto) {})
        .state;
  };
  ASSERT_EQ(start(), WeaselServiceState::MaintenanceFinished);
  ASSERT_EQ(start(), WeaselServiceState::Ready);
  const auto ipc_id = weasel_sessions_create(view.registry, view.engine);
  ASSERT_NE(ipc_id, 0u);
  const auto session_id = weasel_sessions_lookup(view.registry, ipc_id);
  ASSERT_TRUE(weasel_engine_select_schema(view.engine, session_id, "fixture"));

  effect_context context{view.engine, view.registry, {}};
  weasel_server_callbacks callbacks{};
  // Every legacy engine-operation callback is null: any accidental round
  // trip through the native handler would disconnect the pipe.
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
    if (::WaitForSingleObject(finished.get(), 15000) != WAIT_OBJECT_0)
      std::abort();
  });
  auto signal = wil::scope_exit([&] { ::SetEvent(finished.get()); });
  auto stop = wil::scope_exit([&] { weasel_server_stop(runtime.get()); });

  auto begin_pipe = [&] {
    return weasel_server_start(runtime.get(), pipe.data(), pipe.size(),
                               &callbacks, options, &context);
  };
  ASSERT_EQ(begin_pipe(), 0u);
  ASSERT_TRUE(wait_for_pipe(pipe));
  {
    PipeChannel<PipeMessage> channel(pipe);
    ASSERT_TRUE(channel.Connect());
    auto send = [&](WEASEL_IPC_COMMAND command, DWORD parameter = 0) {
      PipeMessage message{command, parameter, ipc_id};
      return channel.Transact(message);
    };
    auto response = [&] {
      EXPECT_TRUE(channel.HandleResponseData([](LPWSTR body, DWORD) {
        return std::wstring_view(body) == L"response";
      }));
    };
    EXPECT_EQ(send(WEASEL_IPC_ECHO), ipc_id);
    EXPECT_EQ(send(WEASEL_IPC_FOCUS_IN), 0u);
    EXPECT_EQ(send(WEASEL_IPC_PROCESS_KEY_EVENT, 'y'), 1u);
    response();
    EXPECT_EQ(send(WEASEL_IPC_PROCESS_KEY_EVENT, 'i'), 1u);
    response();
    EXPECT_EQ(send(WEASEL_IPC_HIGHLIGHT_CANDIDATE_ON_CURRENT_PAGE, 1), 0u);
    response();
    EXPECT_EQ(send(WEASEL_IPC_CHANGE_PAGE, 0), 0u);
    response();
    EXPECT_EQ(send(WEASEL_IPC_CHANGE_PAGE, 1), 0u);
    response();
    EXPECT_EQ(send(WEASEL_IPC_SELECT_CANDIDATE_ON_CURRENT_PAGE, 0), 0u);
    EXPECT_EQ(weasel_server_stop(runtime.get()), 0u);
  }
  std::string committed;
  engine::WithCommit(view.engine, session_id, [&](const auto& view) {
    if (view.text)
      committed = view.text;
  });
  EXPECT_FALSE(committed.empty());
  ASSERT_EQ(context.events.size(), 6u);
  EXPECT_EQ(context.events[0].command, WEASEL_IPC_FOCUS_IN);
  EXPECT_EQ(context.events[0].effects, WeaselDispatchEffect::Refresh);
  EXPECT_EQ(context.events[0].active, 0u);
  EXPECT_EQ(context.events[1].active, ipc_id);
  EXPECT_EQ(context.events[2].preedit, "yi");
  for (const auto& event : context.events) {
    EXPECT_EQ(event.target, ipc_id);
    EXPECT_EQ(event.effects & WeaselDispatchEffect::Activate, 0u);
  }
  EXPECT_TRUE(weasel_sessions_synced(view.registry, ipc_id));

  context.events.clear();
  ASSERT_EQ(begin_pipe(), 0u);
  ASSERT_TRUE(wait_for_pipe(pipe));
  {
    PipeChannel<PipeMessage> channel(pipe);
    ASSERT_TRUE(channel.Connect());
    auto send = [&](WEASEL_IPC_COMMAND command, DWORD parameter = 0) {
      PipeMessage message{command, parameter, ipc_id};
      return channel.Transact(message);
    };
    EXPECT_EQ(send(WEASEL_IPC_PROCESS_KEY_EVENT, 'n'), 1u);
    EXPECT_EQ(send(WEASEL_IPC_PROCESS_KEY_EVENT, 'i'), 1u);
    EXPECT_EQ(send(WEASEL_IPC_COMMIT_COMPOSITION), 0u);
    EXPECT_EQ(send(WEASEL_IPC_PROCESS_KEY_EVENT, 'y'), 1u);
    EXPECT_EQ(send(WEASEL_IPC_CLEAR_COMPOSITION), 0u);
    EXPECT_EQ(weasel_server_stop(runtime.get()), 0u);
  }
  ASSERT_EQ(context.events.size(), 5u);
  EXPECT_EQ(context.events[2].command, WEASEL_IPC_COMMIT_COMPOSITION);
  EXPECT_EQ(context.events[2].effects, WeaselDispatchEffect::Refresh);
  EXPECT_EQ(context.events[4].command, WEASEL_IPC_CLEAR_COMPOSITION);
  EXPECT_EQ(context.events[4].effects, WeaselDispatchEffect::Refresh);
  EXPECT_TRUE(context.events[4].preedit.empty());

  // Maintenance disables normal operations but highlight and page retain
  // their legacy response/refresh behavior even without a live session.
  context.blocked = true;
  context.events.clear();
  context.lifecycle.clear();
  ASSERT_EQ(begin_pipe(), 0u);
  ASSERT_TRUE(wait_for_pipe(pipe));
  {
    PipeChannel<PipeMessage> channel(pipe);
    ASSERT_TRUE(channel.Connect());
    auto send = [&](WEASEL_IPC_COMMAND command, DWORD parameter = 0) {
      PipeMessage message{command, parameter, ipc_id};
      return channel.Transact(message);
    };
    EXPECT_EQ(send(WEASEL_IPC_START_MAINTENANCE), 0u);
    EXPECT_EQ(send(WEASEL_IPC_END_MAINTENANCE), 0u);
    EXPECT_EQ(send(WEASEL_IPC_START_SESSION), 0u);  // Still blocked.
    EXPECT_EQ(send(WEASEL_IPC_ECHO), 0u);
    EXPECT_EQ(send(WEASEL_IPC_PROCESS_KEY_EVENT, 'y'), 0u);
    EXPECT_EQ(send(WEASEL_IPC_FOCUS_IN), 0u);
    EXPECT_EQ(send(WEASEL_IPC_HIGHLIGHT_CANDIDATE_ON_CURRENT_PAGE, 1), 0u);
    EXPECT_EQ(send(WEASEL_IPC_CHANGE_PAGE, 0), 0u);
    EXPECT_EQ(weasel_server_stop(runtime.get()), 0u);
  }
  ASSERT_EQ(context.events.size(), 5u);
  EXPECT_EQ(context.events[0].command, WEASEL_IPC_START_MAINTENANCE);
  EXPECT_EQ(context.events[1].command, WEASEL_IPC_END_MAINTENANCE);
  EXPECT_EQ(context.events[2].command, WEASEL_IPC_START_SESSION);
  for (std::size_t i = 3; i < context.events.size(); ++i)
    EXPECT_EQ(context.events[i].effects,
              WeaselDispatchEffect::Respond | WeaselDispatchEffect::Refresh);
  EXPECT_EQ(context.probes, 2u);
  EXPECT_EQ(weasel_service_state(view.engine),
            WeaselServiceState::DeployerRunning);
  EXPECT_EQ(weasel_sessions_lookup(view.registry, ipc_id), 0u);

  // Session creation implicitly resumes the service, then initializes
  // style, client metadata, response and activation in that exact order.
  context.blocked = false;
  context.events.clear();
  context.lifecycle.clear();
  std::uint32_t created = 0;
  ASSERT_EQ(begin_pipe(), 0u);
  ASSERT_TRUE(wait_for_pipe(pipe));
  {
    PipeChannel<PipeMessage> channel(pipe);
    ASSERT_TRUE(channel.Connect());
    channel
        << L"session.client_app=FIRST.EXE\nsession.client_app=EXAMPLE.EXE\n.\n";
    PipeMessage add{WEASEL_IPC_START_SESSION, 0, 0};
    created = channel.Transact(add);
    ASSERT_NE(created, 0u);
    EXPECT_GT(created, ipc_id);
    EXPECT_TRUE(channel.HandleResponseData([](LPWSTR body, DWORD) {
      return std::wstring_view(body) == L"created";
    }));
    PipeMessage echo{WEASEL_IPC_ECHO, 0, created};
    EXPECT_EQ(channel.Transact(echo), created);
    EXPECT_EQ(weasel_server_stop(runtime.get()), 0u);
  }
  EXPECT_EQ(context.active_at_finish, 0u);
  EXPECT_EQ(weasel_sessions_active(view.registry), created);
  EXPECT_EQ(weasel_service_state(view.engine), WeaselServiceState::Ready);
  const auto new_session = weasel_sessions_lookup(view.registry, created);
  ASSERT_NE(new_session, 0u);
  char app[256]{};
  EXPECT_TRUE(weasel_engine_get_property(view.engine, new_session, "client_app",
                                         app, sizeof(app)));
  EXPECT_STREQ(app, "example.exe");
  // Compare with the original create/configure/echo chain before a
  // schema has initialized its own ASCII defaults. Do not assume that
  // a just-created raw Rime session already has its final schema state.
  const auto legacy = weasel_engine_create(view.engine);
  ASSERT_NE(legacy, 0u);
  weasel_policy_configure_client(view.policy, view.engine, legacy,
                                 "example.exe", true);
  ASSERT_TRUE(weasel_engine_find(view.engine, legacy));
  EXPECT_EQ(weasel_engine_option(view.engine, new_session, "ascii_mode"),
            weasel_engine_option(view.engine, legacy, "ascii_mode"));
  EXPECT_TRUE(weasel_engine_destroy(view.engine, legacy));
  ASSERT_TRUE(weasel_engine_select_schema(view.engine, new_session, "fixture"));
  weasel_engine_set_option(view.engine, new_session, "ascii_mode", false);
  EXPECT_TRUE(weasel_engine_option(view.engine, new_session, "inline_preedit"));
  EXPECT_FALSE(weasel_engine_option(view.engine, new_session, "soft_cursor"));
  EXPECT_GE(context.lifecycle.size(), 6u);
  ASSERT_GE(context.lifecycle.size(), 3u);
  EXPECT_EQ(context.lifecycle[context.lifecycle.size() - 3], "prepare");
  EXPECT_EQ(context.lifecycle[context.lifecycle.size() - 2], "normalize");
  EXPECT_EQ(context.lifecycle.back(), "finish");
  EXPECT_NE(
      std::find(context.lifecycle.begin(), context.lifecycle.end(), "base"),
      context.lifecycle.end());
  EXPECT_NE(
      std::find(context.lifecycle.begin(), context.lifecycle.end(), "warmup"),
      context.lifecycle.end());

  context.events.clear();
  context.lifecycle.clear();
  const auto probes = context.probes;
  ASSERT_EQ(begin_pipe(), 0u);
  ASSERT_TRUE(wait_for_pipe(pipe));
  {
    PipeChannel<PipeMessage> channel(pipe);
    ASSERT_TRUE(channel.Connect());
    auto send = [&](WEASEL_IPC_COMMAND command, DWORD parameter = 0,
                    DWORD id = 0) {
      PipeMessage message{command, parameter, id};
      return channel.Transact(message);
    };
    // LOWORD matches the native tray-menu semantics, including id=0 routing
    // to the active session. All operations have null legacy callbacks.
    EXPECT_EQ(send(WEASEL_IPC_TRAY_COMMAND, 40013u), 1u);
    EXPECT_EQ(send(WEASEL_IPC_TRAY_COMMAND, 0xabcd0000u | 40014u), 1u);
    EXPECT_EQ(send(WEASEL_IPC_FOCUS_OUT, 0, created), 0u);
    EXPECT_EQ(send(WEASEL_IPC_UPDATE_INPUT_POS, 0x00002001, created), 0u);
    EXPECT_EQ(send(WEASEL_IPC_END_SESSION, 0, created), 0u);
    // An already-ready resume should not probe the Windows deployer again,
    // but must still retire any session/style state.
    EXPECT_EQ(send(WEASEL_IPC_END_MAINTENANCE), 0u);
    EXPECT_EQ(weasel_server_stop(runtime.get()), 0u);
  }
  EXPECT_EQ(context.probes, probes);
  EXPECT_EQ(context.lifecycle,
            (std::vector<std::string>{"hide", "move", "hide", "clear"}));
  ASSERT_EQ(context.events.size(), 4u);
  EXPECT_EQ(context.events[0].command, WEASEL_IPC_TRAY_COMMAND);
  EXPECT_EQ(context.events[0].target, created);
  EXPECT_TRUE(context.events[0].ascii_mode);
  EXPECT_FALSE(context.events[1].ascii_mode);
  EXPECT_EQ(context.events[2].command, WEASEL_IPC_UPDATE_INPUT_POS);
  EXPECT_EQ(context.events[2].active, 0u);
  EXPECT_EQ(context.events[3].command, WEASEL_IPC_END_SESSION);
  EXPECT_EQ(context.events[3].effects, WeaselDispatchEffect::EraseStyle);
  EXPECT_EQ(weasel_sessions_lookup(view.registry, created), 0u);
  EXPECT_EQ(weasel_sessions_active(view.registry), 0u);

  // Destroy the owner with a live logical session, without an additional
  // native service-stop call. A new owner must acquire the process runtime.
  ASSERT_NE(weasel_sessions_create(view.registry, view.engine), 0u);
  stop.release();
  runtime.reset();
  runtime.reset(weasel_server_runtime_create());
  ASSERT_TRUE(runtime);
  const auto next = weasel_server_prepare_engine(runtime.get(), &traits, 42);
  ASSERT_TRUE(next.engine);
  EXPECT_EQ(weasel_sessions_active(next.registry), 0u);
  EXPECT_EQ(weasel_service_state(next.engine), WeaselServiceState::Stopped);
}
}  // namespace
