#include <windows.h>
#include <gtest/gtest.h>
#include <WeaselIPC.h>
#include <PipeChannel.h>
#include <weasel_engine_dispatch.h>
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
};

struct effect_context {
  const WeaselEngine* engine;
  WeaselSessionRegistry* registry;
  std::vector<observed_effect> events;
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

bool wait_for_pipe(const std::wstring& name) {
  for (int attempt = 0; attempt < 200; ++attempt) {
    if (::WaitNamedPipeW(name.c_str(), 20))
      return true;
    std::this_thread::sleep_for(std::chrono::milliseconds(10));
  }
  return false;
}

TEST_F(EngineFixture, ServerDispatchesDirectlyToRealEngine) {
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
  std::unique_ptr<WeaselEngine, decltype(&weasel_engine_free)> engine(
      weasel_engine_prepare(&traits), weasel_engine_free);
  ASSERT_TRUE(engine);
  std::unique_ptr<WeaselSessionRegistry, decltype(&weasel_sessions_free)>
      registry(weasel_sessions_new(42), weasel_sessions_free);
  std::unique_ptr<WeaselEnginePolicy, decltype(&weasel_policy_free)> policy(
      weasel_policy_new(), weasel_policy_free);
  std::unique_ptr<WeaselPresentation, decltype(&weasel_presentation_free)>
      presentation(weasel_presentation_new(), weasel_presentation_free);
  auto state = WeaselServiceState::Stopped;
  auto start = [&] {
    return engine::StartService(
               engine.get(), registry.get(), policy.get(), presentation.get(),
               {false, false, false, false}, state, [](auto, auto, auto) {})
        .state;
  };
  ASSERT_EQ(start(), WeaselServiceState::MaintenanceFinished);
  ASSERT_EQ(start(), WeaselServiceState::Ready);
  const auto ipc_id = weasel_sessions_create(registry.get(), engine.get());
  ASSERT_NE(ipc_id, 0u);
  const auto session_id = weasel_sessions_lookup(registry.get(), ipc_id);
  ASSERT_TRUE(weasel_engine_select_schema(engine.get(), session_id, "fixture"));

  effect_context context{engine.get(), registry.get(), {}};
  std::unique_ptr<weasel_server_runtime, decltype(&weasel_server_runtime_free)>
      runtime(weasel_server_runtime_create(), weasel_server_runtime_free);
  ASSERT_TRUE(runtime);
  weasel_server_callbacks callbacks{};
  // Every legacy engine-operation callback is null: any accidental round
  // trip through the native handler would disconnect the pipe.
  callbacks.session_effects = record_effect;
  const weasel_engine_binding binding{engine.get(), registry.get(), 0};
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
                               &callbacks, binding, &context);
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
  engine::WithCommit(engine.get(), session_id, [&](const auto& view) {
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
  EXPECT_TRUE(weasel_sessions_synced(registry.get(), ipc_id));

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
  weasel_service_stop(engine.get(), registry.get());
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
    EXPECT_EQ(send(WEASEL_IPC_ECHO), 0u);
    EXPECT_EQ(send(WEASEL_IPC_PROCESS_KEY_EVENT, 'y'), 0u);
    EXPECT_EQ(send(WEASEL_IPC_FOCUS_IN), 0u);
    EXPECT_EQ(send(WEASEL_IPC_HIGHLIGHT_CANDIDATE_ON_CURRENT_PAGE, 1), 0u);
    EXPECT_EQ(send(WEASEL_IPC_CHANGE_PAGE, 0), 0u);
    EXPECT_EQ(weasel_server_stop(runtime.get()), 0u);
  }
  ASSERT_EQ(context.events.size(), 2u);
  for (const auto& event : context.events)
    EXPECT_EQ(event.effects,
              WeaselDispatchEffect::Respond | WeaselDispatchEffect::Refresh);
}
}  // namespace
