#include <gtest/gtest.h>
#define NOMINMAX
#include <windows.h>
#include <weasel_engine_dispatch.h>
#include <weasel_engine_runtime.h>
#include <weasel_engine_service.h>
#include <algorithm>
#include <chrono>
#include <iostream>
#include <memory>
#include <optional>
#include <spanstream>
#include <string>
#include <tuple>
#include <vector>
#include "fixture.h"

namespace {
using namespace weasel::test;
using namespace weasel;
using Cmd = WeaselCommand;
constexpr auto send = WeaselDispatchEffect::Respond;
constexpr auto refresh = WeaselDispatchEffect::Refresh;
constexpr auto activate = WeaselDispatchEffect::Activate;
constexpr auto erase = WeaselDispatchEffect::EraseStyle;

TEST(Dispatch, ClientMetadataMatchesNativeReader) {
  std::vector<std::wstring> requests{
      L"session.client_app=TEST.EXE\n.\n",
      L"session.client_app=FIRST\nsession.client_app=LAST\n.\nignored\n",
      L"session.client_app=FIRST\nsession.client_app=incomplete",
      L"session.client_app=incomplete",
      L"session.client_app=\n.\n",
      L"SESSION.CLIENT_APP=not-a-match\n",
      L"session.client_app=\u4e2d\u6587.EXE\r\n",
      L".\nsession.client_app=ignored\n",
  };
  requests.emplace_back(L"session.client_app=X\0Y\n", 24);
  for (auto& request : requests) {
    std::optional<std::wstring> legacy, migrated;
    std::wispanstream stream(std::span{request.data(), request.size()});
    std::wstring line;
    while (stream.good()) {
      std::getline(stream, line);
      if (!stream.good() || line == L".")
        break;
      constexpr std::wstring_view key = L"session.client_app=";
      if (line.starts_with(key))
        legacy = line.substr(key.size());
    }
    size_t offset = 0, length = 0;
    if (weasel_client_app_span(request.data(), request.size(), &offset,
                               &length)) {
      ASSERT_LE(offset + length, request.size());
      migrated = request.substr(offset, length);
    }
    EXPECT_EQ(legacy, migrated);
  }
}

TEST_F(EngineFixture, DispatchPreservesEffectsAndRealInput) {
  const auto shared = Utf8(root / "shared");
  const auto user = Utf8(root / "user");
  const auto log = Utf8(root / "log");
  const WeaselRuntimeTraits traits{shared.c_str(),
                                   user.c_str(),
                                   nullptr,
                                   "Weasel dispatch test",
                                   "weasel-test",
                                   "1.0",
                                   "rime.weasel.dispatch.test",
                                   log.c_str()};
  std::unique_ptr<WeaselEngine, decltype(&weasel_engine_free)> engine(
      weasel_engine_prepare(&traits), weasel_engine_free);
  ASSERT_NE(engine, nullptr);
  using Registry =
      std::unique_ptr<WeaselSessionRegistry, decltype(&weasel_sessions_free)>;
  Registry old(weasel_sessions_new(42), weasel_sessions_free);
  Registry now(weasel_sessions_new(43), weasel_sessions_free);
  std::unique_ptr<WeaselEnginePolicy, decltype(&weasel_policy_free)> policy(
      weasel_policy_new(), weasel_policy_free);
  std::unique_ptr<WeaselPresentation, decltype(&weasel_presentation_free)>
      presentation(weasel_presentation_new(), weasel_presentation_free);
  auto state = WeaselServiceState::Stopped;
  auto start = [&] {
    return engine::StartService(
               engine.get(), now.get(), policy.get(), presentation.get(),
               {false, false, false, false}, state, [](auto, auto, auto) {})
        .state;
  };
  ASSERT_EQ(start(), WeaselServiceState::MaintenanceFinished);
  ASSERT_EQ(start(), WeaselServiceState::Ready);
  const auto old_id = weasel_sessions_create(old.get(), engine.get());
  const auto new_id = weasel_sessions_create(now.get(), engine.get());
  ASSERT_NE(old_id, 0u);
  ASSERT_NE(new_id, 0u);
  const auto a = weasel_sessions_lookup(old.get(), old_id);
  const auto b = weasel_sessions_lookup(now.get(), new_id);
  ASSERT_TRUE(weasel_engine_select_schema(engine.get(), a, "fixture"));
  ASSERT_TRUE(weasel_engine_select_schema(engine.get(), b, "fixture"));

  auto dispatch = [&](WeaselDispatchRequest request) {
    WeaselDispatchResult result{};
    EXPECT_TRUE(weasel_dispatch(engine.get(), now.get(), &request, &result));
    return result;
  };
  auto expect = [&](WeaselDispatchRequest request, uint32_t effects,
                    bool handled, uint32_t target) {
    const auto result = dispatch(request);
    EXPECT_EQ(result.effects, effects);
    EXPECT_EQ(!!result.handled, handled);
    EXPECT_EQ(result.target, target);
  };
  EXPECT_TRUE(dispatch({Cmd::Find, new_id}).handled);
  EXPECT_FALSE(dispatch({Cmd::Find, 0}).handled);
  expect({Cmd::FocusIn, new_id}, refresh | activate, false, new_id);
  // The adapter must send, refresh, and only then apply activation.
  EXPECT_EQ(weasel_sessions_active(now.get()), 0u);
  weasel_sessions_set_active(now.get(), new_id);
  expect({Cmd::Position, new_id}, 0, false, new_id);
  expect({Cmd::FocusOut, new_id}, 0, false, new_id);
  EXPECT_EQ(weasel_sessions_active(now.get()), 0u);
  expect({Cmd::Position, new_id}, refresh | activate, false, new_id);
  weasel_sessions_set_active(now.get(), new_id);

  auto snapshot = [&](RimeSessionId session) {
    std::tuple<std::string, int, int, std::vector<std::string>> result;
    engine::WithContext(engine.get(), session, [&](const auto& ctx) {
      std::get<0>(result) = ctx.preedit ? ctx.preedit : "";
      std::get<1>(result) = ctx.highlighted;
      std::get<2>(result) = ctx.page_no;
      for (size_t i = 0; i < ctx.num_candidates; ++i) {
        WeaselCandidateView candidate{};
        EXPECT_TRUE(weasel_engine_candidate_at(&ctx, i, &candidate));
        std::get<3>(result).emplace_back(candidate.text ? candidate.text : "");
      }
    });
    return result;
  };
  auto key = [&](uint16_t code) {
    const auto handled = weasel_engine_process_key(engine.get(), a, code, 0);
    expect({.command = Cmd::Key, .id = new_id, .keycode = code},
           send | refresh | activate, !!handled, new_id);
    EXPECT_EQ(snapshot(a), snapshot(b));
  };
  key('y');
  key('i');
  ASSERT_GE(std::get<3>(snapshot(b)).size(), 2u);
  expect({Cmd::Highlight, new_id, 1}, send | refresh,
         !!weasel_engine_highlight(engine.get(), a, 1), new_id);
  EXPECT_EQ(snapshot(a), snapshot(b));
  for (bool backward : {false, true}) {
    expect({.command = Cmd::Page, .id = new_id, .value = backward},
           send | refresh,
           !!weasel_engine_change_page(engine.get(), a, backward), new_id);
    EXPECT_EQ(snapshot(a), snapshot(b));
  }
  weasel_engine_select(engine.get(), a, 0);
  expect({Cmd::Select, new_id, 0}, 0, false, new_id);
  auto commit = [&](RimeSessionId session) {
    std::string result;
    engine::WithCommit(engine.get(), session, [&](const auto& view) {
      if (view.text)
        result = view.text;
    });
    return result;
  };
  const auto selected = commit(a);
  EXPECT_FALSE(selected.empty());
  EXPECT_EQ(selected, commit(b));
  key('n');
  key('i');
  weasel_engine_commit(engine.get(), a);
  expect({Cmd::Commit, new_id}, refresh | activate, false, new_id);
  EXPECT_EQ(commit(a), commit(b));
  key('y');
  weasel_engine_clear(engine.get(), a);
  expect({Cmd::Clear, new_id}, refresh | activate, false, new_id);
  EXPECT_EQ(snapshot(a), snapshot(b));

  expect(
      {.command = Cmd::SetOption, .id = 0, .value = true, .name = "ascii_mode"},
      refresh, false, new_id);
  EXPECT_TRUE(weasel_engine_option(engine.get(), b, "ascii_mode"));
  std::uint32_t target{};
  ASSERT_TRUE(
      weasel_engine_set_ascii_mode(engine.get(), now.get(), 0, false, &target));
  EXPECT_EQ(target, new_id);
  EXPECT_FALSE(weasel_engine_option(engine.get(), b, "ascii_mode"));
  ASSERT_TRUE(weasel_engine_set_ascii_mode(engine.get(), now.get(), new_id,
                                           true, &target));
  EXPECT_EQ(target, new_id);
  EXPECT_TRUE(weasel_engine_option(engine.get(), b, "ascii_mode"));
  weasel_sessions_set_synced(now.get(), new_id, true);
  EXPECT_TRUE(engine::SessionStyle(
      presentation.get(), now.get(), engine.get(), new_id, true,
      [&](RimeSessionId session, const char* schema) {
        EXPECT_EQ(session, b);
        EXPECT_STREQ(schema, "fixture");
        // The old synced flag still exists during native rendering.
        EXPECT_TRUE(weasel_sessions_synced(now.get(), new_id));
        EXPECT_EQ(weasel_presentation_observe_schema(presentation.get(),
                                                     now.get(), new_id, schema),
                  WeaselSchemaChange::Unchanged);
      }));
  EXPECT_FALSE(weasel_sessions_synced(now.get(), new_id));
  EXPECT_TRUE(engine::WithPresentationStatus(
      presentation.get(), now.get(), engine.get(), new_id, b,
      [&](const auto& view, WeaselSchemaChange change) {
        EXPECT_STREQ(view.schema_id, "fixture");
        EXPECT_EQ(change, WeaselSchemaChange::Unchanged);
        EXPECT_TRUE(view.ascii_mode);
      }));
  weasel_presentation_remember_schema(presentation.get(), "another");
  weasel_sessions_set_synced(now.get(), new_id, true);
  EXPECT_TRUE(engine::WithPresentationStatus(
      presentation.get(), now.get(), engine.get(), new_id, b,
      [&](const auto& view, WeaselSchemaChange change) {
        EXPECT_STREQ(view.schema_id, "fixture");
        EXPECT_EQ(change, WeaselSchemaChange::Reload);
        EXPECT_FALSE(weasel_sessions_synced(now.get(), new_id));
      }));
  // A schema's inline override updates both native options when the UI style
  // differs, without the old second FFI call.
  weasel_engine_set_option(engine.get(), b, "inline_preedit", false);
  weasel_engine_set_option(engine.get(), b, "soft_cursor", true);
  EXPECT_TRUE(weasel_policy_apply_inline(policy.get(), engine.get(), b, true,
                                         false, false, true));
  EXPECT_TRUE(weasel_engine_option(engine.get(), b, "inline_preedit"));
  EXPECT_FALSE(weasel_engine_option(engine.get(), b, "soft_cursor"));
  // Theme refresh also records ASCII and clears the synced flag, preserving
  // the session's existing last-schema cache.
  weasel_sessions_set_synced(now.get(), new_id, true);
  EXPECT_TRUE(engine::SessionStyle(presentation.get(), now.get(), engine.get(),
                                   new_id, false, [](auto, auto) {}));
  EXPECT_FALSE(weasel_sessions_synced(now.get(), new_id));
  for (const auto* name : {"explorer.exe", "Explorer.exe", "example.exe", ""}) {
    weasel_engine_set_property(engine.get(), b, "client_app", name);
    char buffer[256]{};
    const bool found =
        weasel_engine_get_property(engine.get(), b, "client_app", buffer, 255);
    EXPECT_EQ(!!weasel_tray_refresh_delayed(engine.get(), b),
              !found || std::string(buffer) == "explorer.exe");
  }
  weasel_engine_set_option(engine.get(), b, "ascii_mode", false);

  // Existing dispatch sequence: lookup, action, then mark active.
  // The Rust command path combines lookup and action; native UI/IPC are
  // identical and not included in this microbenchmark.
  auto old_run = [&] {
    for (int i = 0; i < 2000; ++i) {
      for (uint16_t c : {'y', 'i'}) {
        weasel_engine_process_key(
            engine.get(), weasel_sessions_lookup(old.get(), old_id), c, 0);
        weasel_sessions_set_active(old.get(), old_id);
      }
      weasel_engine_clear(engine.get(),
                          weasel_sessions_lookup(old.get(), old_id));
      weasel_sessions_set_active(old.get(), old_id);
    }
  };
  auto new_run = [&] {
    for (int i = 0; i < 2000; ++i) {
      for (uint16_t c : {'y', 'i'}) {
        WeaselDispatchRequest request{
            .command = Cmd::Key, .id = new_id, .keycode = c};
        WeaselDispatchResult result{};
        weasel_dispatch(engine.get(), now.get(), &request, &result);
        if (result.effects & activate)
          weasel_sessions_set_active(now.get(), result.target);
      }
      WeaselDispatchRequest request{Cmd::Clear, new_id};
      WeaselDispatchResult result{};
      weasel_dispatch(engine.get(), now.get(), &request, &result);
      if (result.effects & activate)
        weasel_sessions_set_active(now.get(), result.target);
    }
  };
  auto measure = [&](auto&& run) {
    const auto begin = std::chrono::steady_clock::now();
    run();
    return std::chrono::duration<double, std::micro>(
               std::chrono::steady_clock::now() - begin)
               .count() /
           2000;
  };
  old_run();
  new_run();
  double old_us = 1e9, new_us = 1e9;
  for (int i = 0; i < 5; ++i) {
    old_us = std::min(old_us, measure(old_run));
    new_us = std::min(new_us, measure(new_run));
  }
  EXPECT_EQ(snapshot(a), snapshot(b));
  std::cout << "Session dispatch (yi + clear): C++ " << old_us << " us, Rust "
            << new_us << " us per sequence\n";
  expect({Cmd::Remove, new_id}, erase, false, new_id);
  EXPECT_FALSE(weasel_engine_find(engine.get(), b));
  weasel_sessions_clear(old.get(), engine.get());
  EXPECT_EQ(weasel_service_stop(engine.get(), now.get()),
            WeaselServiceState::Stopped);
  // Maintenance retains legacy effects for the exceptional commands.
  expect({Cmd::Key, new_id}, 0, false, new_id);
  expect({Cmd::Find, new_id}, 0, false, new_id);
  expect({Cmd::Remove, new_id}, 0, false, new_id);
  expect({Cmd::Highlight, new_id}, send | refresh, false, new_id);
  expect({Cmd::Page, new_id}, send | refresh, false, new_id);
  expect({.command = Cmd::SetOption, .id = 0, .name = "ascii_mode"}, refresh,
         false, 0);
  expect({Cmd::FocusOut, new_id}, 0, false, new_id);
}
}  // namespace
