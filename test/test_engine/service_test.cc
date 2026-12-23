#include <gtest/gtest.h>
#define NOMINMAX
#include <windows.h>
#include <weasel_engine_runtime.h>
#include <weasel_engine_service.h>
#include <WeaselIPCData.h>
#include <algorithm>
#include <chrono>
#include <iostream>
#include <memory>
#include <stdexcept>
#include <string>
#include <vector>
#include "fixture.h"

namespace {
using namespace weasel::test;
using namespace weasel;
using State = WeaselServiceState;

TEST_F(EngineFixture, ServiceLifecycleWithRealDeploymentAndSessions) {
  std::ofstream(root / "shared/weasel.yaml") << R"yaml(config_version: '1.0'
global_ascii: true
show_notifications: [schema]
show_notifications_time: 456
app_options:
  example.exe:
    ascii_mode: true
    inline_preedit: false
style:
  color_scheme: global_light
  color_scheme_dark: global_dark
  font_point: 19
preset_color_schemes:
  global_light:
    back_color: '0x123456'
  global_dark:
    back_color: '0xabcdef'
)yaml";
  const auto shared = Utf8(root / "shared");
  const auto user = Utf8(root / "user");
  const auto log = Utf8(root / "log");
  const WeaselRuntimeTraits traits{shared.c_str(),
                                   user.c_str(),
                                   nullptr,
                                   "Weasel service test",
                                   "weasel-test",
                                   "1.0",
                                   "rime.weasel.service.test",
                                   log.c_str()};
  std::unique_ptr<WeaselEngine, decltype(&weasel_engine_free)> engine(
      weasel_engine_prepare(&traits), weasel_engine_free);
  ASSERT_NE(engine, nullptr);
  std::unique_ptr<WeaselSessionRegistry, decltype(&weasel_sessions_free)>
      sessions(weasel_sessions_new(42), weasel_sessions_free);
  std::unique_ptr<WeaselEnginePolicy, decltype(&weasel_policy_free)> policy(
      weasel_policy_new(), weasel_policy_free);
  std::unique_ptr<WeaselPresentation, decltype(&weasel_presentation_free)>
      presentation(weasel_presentation_new(), weasel_presentation_free);

  State cached = State::Stopped;
  UIStyle style{};
  std::vector<WeaselStyleLayer> layers;
  auto start = [&](bool blocked, bool resume, bool render = true,
                   bool dark = true) {
    layers.clear();
    return engine::StartService(
        engine.get(), sessions.get(), policy.get(), presentation.get(),
        WeaselServiceOptions{blocked, resume, render, dark}, cached,
        [&](const WeaselConfig* config, WeaselStyleLayer layer,
            const char* theme) {
          layers.push_back(layer);
          ResolveUIStyle(engine::StyleReader(config), style,
                         layer == WeaselStyleLayer::Base, theme,
                         layer == WeaselStyleLayer::Colors);
        });
  };

  auto result = start(true, false);
  EXPECT_EQ(result.state, State::DeployerRunning);
  EXPECT_EQ(cached, result.state);
  EXPECT_TRUE(result.attempted);
  EXPECT_FALSE(result.style_loaded);
  EXPECT_TRUE(layers.empty());
  EXPECT_EQ(weasel_engine_create(engine.get()), 0u);
  EXPECT_EQ(engine::OpenConfig(engine.get(), "weasel"), nullptr);

  result = start(false, true);
  ASSERT_EQ(result.state, State::MaintenanceFinished);
  ASSERT_EQ(cached, result.state);
  // The native worker has joined, but first-run maintenance deliberately
  // leaves the application disabled until another resume.
  auto* api = rime_get_api();
  ASSERT_TRUE(api->deploy_config_file("weasel.yaml", "config_version"));

  result = start(false, true);
  ASSERT_EQ(result.state, State::Ready);
  EXPECT_EQ(cached, result.state);
  EXPECT_TRUE(result.attempted);
  EXPECT_TRUE(result.style_loaded);
  EXPECT_EQ(layers,
            (std::vector{WeaselStyleLayer::Base, WeaselStyleLayer::Colors}));
  EXPECT_EQ(style.font_point, 19);
  EXPECT_EQ(style.back_color, static_cast<int>(0xffabcdef));
  EXPECT_EQ(weasel_presentation_notification_time(presentation.get()), 456);
  EXPECT_EQ(
      weasel_presentation_schema_timeout(presentation.get(), policy.get()),
      456);

  // Ready-state resume must not rerun configuration or maintenance.
  result = start(true, true);
  EXPECT_EQ(result.state, State::Ready);
  EXPECT_FALSE(result.attempted);
  EXPECT_FALSE(result.style_loaded);
  EXPECT_TRUE(layers.empty());

  const auto first = weasel_sessions_create(sessions.get(), engine.get());
  ASSERT_NE(first, 0u);
  const auto id = weasel_sessions_lookup(sessions.get(), first);
  ASSERT_NE(id, 0u);
  ASSERT_TRUE(weasel_engine_select_schema(engine.get(), id, "fixture"));
  weasel_policy_configure_client(policy.get(), engine.get(), id, "example.exe",
                                 true);
  EXPECT_TRUE(weasel_engine_option(engine.get(), id, "ascii_mode"));
  EXPECT_EQ(weasel_policy_inline(policy.get(), engine.get(), id, true, true),
            0);
  weasel_sessions_record_ascii(sessions.get(), first, true);
  const auto peer = weasel_sessions_create(sessions.get(), engine.get());
  ASSERT_NE(peer, 0u);
  const auto peer_id = weasel_sessions_lookup(sessions.get(), peer);
  EXPECT_TRUE(weasel_engine_option(engine.get(), peer_id, "ascii_mode"));
  weasel_sessions_set_synced(sessions.get(), peer, true);
  weasel_sessions_set_active(sessions.get(), peer);

  // Force initialization against an already-running runtime is safe.
  result = start(false, false, false);
  EXPECT_EQ(result.state, State::Ready);
  EXPECT_TRUE(result.attempted);
  EXPECT_FALSE(result.style_loaded);
  EXPECT_TRUE(layers.empty());
  EXPECT_EQ(weasel_sessions_lookup(sessions.get(), first), id);
  EXPECT_TRUE(weasel_engine_find(engine.get(), peer_id));

  EXPECT_EQ(weasel_service_stop(engine.get(), sessions.get()), State::Stopped);
  EXPECT_EQ(weasel_service_stop(engine.get(), sessions.get()), State::Stopped);
  EXPECT_EQ(weasel_sessions_lookup(sessions.get(), first), 0u);
  EXPECT_EQ(weasel_sessions_lookup(sessions.get(), peer), 0u);
  EXPECT_EQ(weasel_sessions_active(sessions.get()), 0u);
  EXPECT_FALSE(weasel_sessions_synced(sessions.get(), peer));
  EXPECT_FALSE(weasel_engine_find(engine.get(), id));
  EXPECT_FALSE(weasel_engine_find(engine.get(), peer_id));
  EXPECT_EQ(weasel_engine_create(engine.get()), 0u);

  result = start(true, true);
  EXPECT_EQ(result.state, State::DeployerRunning);
  EXPECT_TRUE(layers.empty());
  result = start(false, true);
  ASSERT_EQ(result.state, State::Ready);
  const auto resumed = weasel_sessions_create(sessions.get(), engine.get());
  ASSERT_GT(resumed, peer);
  const auto resumed_id = weasel_sessions_lookup(sessions.get(), resumed);
  EXPECT_NE(resumed_id, id);
  EXPECT_NE(resumed_id, peer_id);
  ASSERT_TRUE(weasel_engine_select_schema(engine.get(), resumed_id, "fixture"));
  ASSERT_TRUE(weasel_engine_process_key(engine.get(), resumed_id, 'y', 0));
  ASSERT_TRUE(weasel_engine_process_key(engine.get(), resumed_id, 'i', 0));
  EXPECT_TRUE(engine::WithContext(
      engine.get(), resumed_id,
      [](const auto& ctx) { EXPECT_GE(ctx.num_candidates, 2u); }));

  // A foreign parity runtime cannot be started by the service. Its failure
  // must not finalize the live owner or leave the native status marked Ready.
  std::unique_ptr<WeaselEngine, decltype(&weasel_engine_free)> borrowed(
      weasel_engine_new(api), weasel_engine_free);
  ASSERT_NE(borrowed, nullptr);
  std::unique_ptr<WeaselSessionRegistry, decltype(&weasel_sessions_free)> other(
      weasel_sessions_new(42), weasel_sessions_free);
  State failed = State::Ready;
  auto bad = engine::StartService(
      borrowed.get(), other.get(), policy.get(), presentation.get(),
      WeaselServiceOptions{false, false, true, false}, failed,
      [](auto, auto, auto) {
        ADD_FAILURE() << "rendered after startup failure";
      });
  EXPECT_EQ(bad.state, State::Failed);
  EXPECT_EQ(failed, State::Failed);
  EXPECT_FALSE(bad.style_loaded);
  EXPECT_TRUE(weasel_engine_find(engine.get(), resumed_id));

  // A native renderer exception returns through Rust, with its config
  // borrow gone before subsequent initialization or shutdown.
  EXPECT_THROW(
      engine::StartService(
          engine.get(), sessions.get(), policy.get(), presentation.get(),
          WeaselServiceOptions{false, false, true, false}, cached,
          [](auto, auto, auto) { throw std::runtime_error("render"); }),
      std::runtime_error);
  EXPECT_EQ(cached, State::Ready);
  EXPECT_EQ(weasel_service_stop(engine.get(), sessions.get()), State::Stopped);

  // Side-by-side restart benchmark against the previous C++ orchestration.
  // Native rendering is unchanged; include its style resolver, not the HWND.
  auto old_cycle = [&] {
    EXPECT_EQ(weasel_engine_start(engine.get()), 0);
    {
      auto config = engine::OpenConfig(engine.get(), "weasel");
      if (!config) {
        ADD_FAILURE() << "missing deployed config";
        return;
      }
      engine::BaseStyle(presentation.get(), config.get(), true,
                        [&](const WeaselConfig* layer, WeaselStyleLayer kind,
                            const char* name) {
                          ResolveUIStyle(engine::StyleReader(layer), style,
                                         kind == WeaselStyleLayer::Base, name,
                                         kind == WeaselStyleLayer::Colors);
                          if (kind == WeaselStyleLayer::Base)
                            weasel_policy_load_notifications(policy.get(),
                                                             layer, true);
                        });
      int global_ascii = 0;
      if (weasel_engine_config_bool(config.get(), "global_ascii",
                                    &global_ascii))
        weasel_sessions_set_global_ascii(sessions.get(), global_ascii);
      weasel_presentation_configure(presentation.get(), config.get());
      weasel_policy_load_apps(policy.get(), config.get());
    }
    weasel_presentation_remember_schema(presentation.get(), "");
    weasel_sessions_clear(sessions.get(), engine.get());
    weasel_engine_stop(engine.get());
  };
  auto new_cycle = [&] {
    auto migrated = start(false, false);
    EXPECT_EQ(migrated.state, State::Ready);
    EXPECT_TRUE(migrated.style_loaded);
    EXPECT_EQ(weasel_service_stop(engine.get(), sessions.get()),
              State::Stopped);
  };
  auto measure = [&](auto&& cycle) {
    constexpr int iterations = 10;
    const auto begin = std::chrono::steady_clock::now();
    for (int i = 0; i < iterations; ++i)
      cycle();
    return std::chrono::duration<double, std::milli>(
               std::chrono::steady_clock::now() - begin)
               .count() /
           iterations;
  };
  old_cycle();
  new_cycle();
  double old_ms = 1e9, new_ms = 1e9;
  for (int i = 0; i < 5; ++i) {
    if (i % 2 == 0) {
      old_ms = std::min(old_ms, measure(old_cycle));
      new_ms = std::min(new_ms, measure(new_cycle));
    } else {
      new_ms = std::min(new_ms, measure(new_cycle));
      old_ms = std::min(old_ms, measure(old_cycle));
    }
  }
  std::cout << "Service restart with config (minimum of five): C++ " << old_ms
            << " ms, Rust " << new_ms << " ms per cycle\n";
}
}  // namespace
