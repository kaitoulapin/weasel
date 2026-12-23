#include <gtest/gtest.h>
#define NOMINMAX
#include <windows.h>
#include <weasel_engine.h>
#include <weasel_engine_runtime.h>
#include <weasel_engine_response.h>
#include <weasel_engine_snapshot.h>
#include <weasel_archive.h>
#include <chrono>
#include <iostream>
#include <memory>
#include <string>
#include "fixture.h"
#include "snapshot_fixture.h"

import weasel.text;

namespace {
using namespace weasel::test;
using EnginePtr = std::unique_ptr<WeaselEngine, decltype(&weasel_engine_free)>;

// Keep the previous C++ assembly as a test-only reference.
void LegacyCandidateInfo(weasel::CandidateInfo& cinfo,
                         const WeaselContextView& ctx) {
  using namespace weasel;
  cinfo.candies.resize(ctx.num_candidates);
  cinfo.comments.resize(ctx.num_candidates);
  cinfo.labels.resize(ctx.num_candidates);
  for (size_t i = 0; i < ctx.num_candidates; ++i) {
    WeaselCandidateView candidate{};
    if (!weasel_engine_candidate_at(&ctx, i, &candidate))
      continue;
    cinfo.candies[i].str =
        escape_string(u8tow(candidate.text ? candidate.text : ""));
    if (candidate.comment)
      cinfo.comments[i].str = escape_string(u8tow(candidate.comment));
    cinfo.labels[i].str =
        candidate.label ? escape_string(u8tow(candidate.label))
                        : escape_string(std::wstring(
                              1, static_cast<wchar_t>(candidate.label_unit)));
  }
  cinfo.highlighted = ctx.highlighted;
  cinfo.currentPage = ctx.page_no;
  cinfo.is_last_page = ctx.is_last_page;
}

bool LegacyFullResponse(const WeaselEngine* native_engine,
                        WeaselSessionRegistry* registry,
                        uint32_t ipc_id,
                        const weasel::UIStyle& session_style,
                        std::wstring& header,
                        std::wstring& body) {
  using namespace weasel;
  WeaselResponseView view{};
  std::wstring commit_text, schema, preedit, suffix, candidates, style;
  const auto session_id = weasel_sessions_lookup(registry, ipc_id);

  weasel::engine::WithCommit(
      native_engine, session_id, [&](const WeaselCommitView& commit) {
        commit_text = u8tow(commit.text ? commit.text : "");
        view.commit = weasel::engine::WideText(commit_text);
      });

  bool is_composing = false;
  bool archive_ok = true;
  weasel::engine::WithStatus(
      native_engine, session_id, [&](const WeaselStatusView& status) {
        is_composing = !!status.composing;
        schema = u8tow(status.schema_id ? status.schema_id : "");
        view.schema = weasel::engine::WideText(schema);
        view.status_flags =
            (!!status.ascii_mode ? 1u : 0u) | (is_composing ? 2u : 0u) |
            (!!status.disabled ? 4u : 0u) | (!!status.full_shape ? 8u : 0u);
        weasel_sessions_observe_ascii(registry, native_engine, ipc_id,
                                      status.ascii_mode);
      });

  weasel::engine::WithContext(
      native_engine, session_id, [&](const WeaselContextView& ctx) {
        const bool has_candidates = ctx.num_candidates > 0;
        CandidateInfo cinfo;
        if (has_candidates)
          LegacyCandidateInfo(cinfo, ctx);
        if (is_composing) {
          view.context_action = true;
          const char* text = ctx.preedit ? ctx.preedit : "";
          const auto composition = [&] {
            preedit = u8tow(text);
            view.preedit = weasel::engine::WideText(preedit);
            if (ctx.sel_start <= ctx.sel_end) {
              view.cursor_present = true;
              view.cursor[0] = utf8towcslen(text, ctx.sel_start);
              view.cursor[1] = utf8towcslen(text, ctx.sel_end);
              view.cursor[2] = utf8towcslen(text, ctx.cursor_pos);
            }
          };
          switch (session_style.preedit_type) {
            case UIStyle::PREVIEW:
              if (ctx.commit_preview) {
                const char* first = ctx.commit_preview;
                preedit = u8tow(first);
                view.preedit = weasel::engine::WideText(preedit);
                view.cursor_present = true;
                view.cursor[0] = utf8towcslen(first, 0);
                view.cursor[1] = view.cursor[2] =
                    utf8towcslen(first, static_cast<int>(std::strlen(first)));
                break;
              }
              [[fallthrough]];
            case UIStyle::COMPOSITION:
              composition();
              break;
            case UIStyle::PREVIEW_ALL: {
              composition();
              // Keep Windows' native printf label formatting and the existing
              // escaped CandidateInfo payload for the legacy archive format.
              suffix = L"  [";
              const bool label_valid = session_style.label_font_point > 0;
              const bool comment_valid = session_style.comment_font_point > 0;
              const std::wstring mark = session_style.mark_text.empty()
                                            ? L"*"
                                            : session_style.mark_text;
              for (size_t i = 0; i < ctx.num_candidates; ++i) {
                std::wstring label;
                if (label_valid) {
                  wchar_t buffer[128];
                  swprintf_s<128>(buffer,
                                  session_style.label_text_format.c_str(),
                                  cinfo.labels.at(i).str.c_str());
                  label = buffer;
                }
                suffix.append(L" ");
                if (i == static_cast<size_t>(ctx.highlighted))
                  suffix.append(mark);
                suffix.append(escape_string(label))
                    .append(cinfo.candies.at(i).str)
                    .append(L" ");
                if (comment_valid)
                  suffix.append(escape_string(cinfo.comments.at(i).str));
              }
              suffix.append(L" ]");
              view.suffix = weasel::engine::WideText(suffix);
              break;
            }
          }
        }
        if (has_candidates) {
          archive_ok = weasel::archive::EncodeCandidates(cinfo, candidates);
          if (archive_ok)
            view.candidates = weasel::engine::WideText(candidates);
        }
      });

  if (!archive_ok)
    return false;
  view.inline_preedit = session_style.inline_preedit;
  view.reserve_mark_space = session_style.reserve_mark_space;
  if (!weasel_sessions_synced(registry, ipc_id)) {
    if (!weasel::archive::EncodeStyle(session_style, style))
      return false;
    view.style = weasel::engine::WideText(style);
    weasel_sessions_set_synced(registry, ipc_id, true);
  }

  return weasel::engine::EncodeResponse(view, header, body);
}

RimeSessionId FakeResponseSession() {
  return 1;
}

TEST(EngineBridge, FullResponseAssemblyMatchesPreviousCpp) {
  RimeApi api = *rime_get_api();
  api.create_session = FakeResponseSession;
  api.get_context = FakeGetContext;
  api.free_context = FakeFreeContext;
  api.get_commit = FakeGetCommit;
  api.free_commit = FakeFreeCommit;
  api.get_status = FakeGetStatus;
  api.free_status = FakeFreeStatus;
  EnginePtr engine{weasel_engine_new(&api), weasel_engine_free};
  ASSERT_NE(engine, nullptr);
  using Registry =
      std::unique_ptr<WeaselSessionRegistry, decltype(&weasel_sessions_free)>;
  Registry old{weasel_sessions_new(42), weasel_sessions_free};
  Registry current{weasel_sessions_new(42), weasel_sessions_free};
  const auto a = weasel_sessions_create(old.get(), engine.get());
  const auto b = weasel_sessions_create(current.get(), engine.get());
  ASSERT_NE(a, 0u);
  ASSERT_NE(b, 0u);
  for (int labels = 0; labels < 3; ++labels) {
    for (int mode = 0; mode < 3; ++mode) {
      for (int flags = 0; flags < 512; ++flags) {
        snapshots = {};
        snapshots.labels = labels;
        snapshots.composing = !(flags & 1);
        snapshots.preview = !(flags & 2);
        snapshots.empty_menu = !!(flags & 4);
        snapshots.available = !(flags & 8);
        snapshots.extended = !!(flags & 128);
        snapshots.partial_offset = !!(flags & 256);
        weasel::UIStyle style;
        style.preedit_type = static_cast<weasel::UIStyle::PreeditType>(mode);
        style.label_font_point = flags & 16 ? 12 : 0;
        style.comment_font_point = flags & 32 ? 12 : 0;
        style.mark_text = flags & 64 ? L"\u2605" : L"";
        style.label_text_format = flags & 128 ? L" [%4s] " : L"%s.";
        style.inline_preedit = !!(flags & 1);
        style.reserve_mark_space = !!(flags & 2);
        weasel_sessions_set_synced(old.get(), a, flags & 64);
        weasel_sessions_set_synced(current.get(), b, flags & 64);

        std::wstring old_header, old_body, new_header, new_body;
        ASSERT_TRUE(LegacyFullResponse(engine.get(), old.get(), a, style,
                                       old_header, old_body));
        ASSERT_TRUE(weasel::engine::BuildResponse(
            engine.get(), current.get(), b, style, new_header, new_body));
        EXPECT_EQ(new_header, old_header)
            << labels << " " << mode << " " << flags;
        EXPECT_EQ(new_body, old_body) << labels << " " << mode << " " << flags;
        EXPECT_EQ(weasel_sessions_synced(old.get(), a),
                  weasel_sessions_synced(current.get(), b));
        if (snapshots.available) {
          EXPECT_EQ(snapshots.commits, snapshots.freed_commits);
          EXPECT_EQ(snapshots.contexts, snapshots.freed_contexts);
          EXPECT_EQ(snapshots.statuses, snapshots.freed_statuses);
        }
      }
    }
  }
}

class ResponseFixture : public EngineFixture {};

TEST_F(ResponseFixture, RealDictionaryFullResponseAndBenchmark) {
  const auto shared = Utf8(root / "shared");
  const auto user = Utf8(root / "user");
  const auto log = Utf8(root / "log");
  const WeaselRuntimeTraits traits{shared.c_str(),
                                   user.c_str(),
                                   nullptr,
                                   "Weasel response test",
                                   "weasel-test",
                                   "1.0",
                                   "rime.weasel.response.test",
                                   log.c_str()};
  EnginePtr engine{weasel_engine_prepare(&traits), weasel_engine_free};
  ASSERT_NE(engine, nullptr);
  ASSERT_EQ(weasel_engine_start(engine.get()), 1);
  using Registry =
      std::unique_ptr<WeaselSessionRegistry, decltype(&weasel_sessions_free)>;
  Registry old{weasel_sessions_new(42), weasel_sessions_free};
  Registry current{weasel_sessions_new(42), weasel_sessions_free};
  const auto a = weasel_sessions_create(old.get(), engine.get());
  const auto b = weasel_sessions_create(current.get(), engine.get());
  ASSERT_NE(a, 0u);
  ASSERT_NE(b, 0u);
  const auto old_id = weasel_sessions_lookup(old.get(), a);
  const auto new_id = weasel_sessions_lookup(current.get(), b);
  ASSERT_TRUE(weasel_engine_select_schema(engine.get(), old_id, "fixture"));
  ASSERT_TRUE(weasel_engine_select_schema(engine.get(), new_id, "fixture"));
  weasel::UIStyle style;
  style.label_font_point = 12;
  style.comment_font_point = 12;
  std::wstring h1, b1, h2, b2;
  auto check = [&] {
    ASSERT_TRUE(LegacyFullResponse(engine.get(), old.get(), a, style, h1, b1));
    ASSERT_TRUE(weasel::engine::BuildResponse(engine.get(), current.get(), b,
                                              style, h2, b2));
    EXPECT_EQ(h1, h2);
    EXPECT_EQ(b1, b2);
  };
  for (int mode = 0; mode < 3; ++mode) {
    style.preedit_type = static_cast<weasel::UIStyle::PreeditType>(mode);
    for (const auto key : {'y', 'i', '1'}) {
      EXPECT_EQ(weasel_engine_process_key(engine.get(), old_id, key, 0),
                weasel_engine_process_key(engine.get(), new_id, key, 0));
      check();
    }
    weasel_engine_clear(engine.get(), old_id);
    weasel_engine_clear(engine.get(), new_id);
  }
  for (const auto key : {'y', 'i'}) {
    EXPECT_EQ(weasel_engine_process_key(engine.get(), old_id, key, 0),
              weasel_engine_process_key(engine.get(), new_id, key, 0));
  }
  style.preedit_type = weasel::UIStyle::COMPOSITION;
  check();
  constexpr int iterations = 20000;
  auto measure = [&](auto&& operation) {
    size_t total = 0;
    bool ok = true;
    const auto begin = std::chrono::steady_clock::now();
    for (int i = 0; i < iterations; ++i) {
      std::wstring header, body;
      ok &= operation(header, body);
      total += header.size() + body.size();
    }
    const auto elapsed = std::chrono::steady_clock::now() - begin;
    EXPECT_TRUE(ok);
    return std::pair{
        std::chrono::duration<double, std::nano>(elapsed).count() / iterations,
        total};
  };
  const auto previous = measure([&](auto& h, auto& body) {
    return LegacyFullResponse(engine.get(), old.get(), a, style, h, body);
  });
  const auto rust = measure([&](auto& h, auto& body) {
    return weasel::engine::BuildResponse(engine.get(), current.get(), b, style,
                                         h, body);
  });
  EXPECT_EQ(previous.second, rust.second);
  std::cout << "Full response assembly (real dictionary): prior C++ "
            << previous.first << " ns, Rust " << rust.first << " ns\n";
  weasel_sessions_clear(old.get(), engine.get());
  weasel_sessions_clear(current.get(), engine.get());
}

}  // namespace
