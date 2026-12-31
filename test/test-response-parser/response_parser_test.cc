#include <windows.h>
#include <boost/archive/text_woarchive.hpp>
#include "../support/boost_archive_oracle.h"
#include <gtest/gtest.h>
#include <pipe_channel.h>
#include <atomic>
#include <barrier>
#include <thread>
#include <vector>
#include <sstream>
#include <string>
#include <string_view>

import weasel.tsf.response_parser;

TEST(ResponseParser, Noop) {
  WCHAR resp[] = L"action=noop\n.\n";
  DWORD len = wcslen(resp);
  std::wstring commit;
  weasel::ipc_context ctx;
  weasel::ipc_status status;
  weasel::response_parser parser(&commit, &ctx, &status);
  EXPECT_TRUE(parser(resp, len));
  EXPECT_TRUE(commit.empty());
  EXPECT_TRUE(ctx.empty());
}

TEST(ResponseParser, CommitPreservesAuxiliaryText) {
  WCHAR resp[] =
      L"action=commit\n"
      L"commit=教這句話上屏=3.14\n.\n";
  DWORD len = wcslen(resp);
  std::wstring commit;
  weasel::ipc_context ctx;
  weasel::ipc_status status;
  ctx.aux.str = L"從前的值";
  weasel::response_parser parser(&commit, &ctx, &status);
  EXPECT_TRUE(parser(resp, len));
  EXPECT_EQ(commit, L"教這句話上屏=3.14");
  EXPECT_TRUE(ctx.preedit.empty());
  EXPECT_EQ(ctx.aux.str, L"從前的值");
  EXPECT_TRUE(ctx.cinfo.candies.empty());
}

TEST(ResponseParser, PreeditAndAuxiliaryText) {
  WCHAR resp[] =
      L"action=ctx\n"
      L"ctx.preedit=寫作串=3.14\n"
      L"ctx.aux=sie'zuoh'chuan=3.14\n.\n";
  DWORD len = wcslen(resp);
  std::wstring commit;
  weasel::ipc_context ctx;
  weasel::ipc_status status;
  weasel::response_parser parser(&commit, &ctx, &status);
  EXPECT_TRUE(parser(resp, len));
  EXPECT_TRUE(commit.empty());
  EXPECT_EQ(ctx.preedit.str, L"寫作串=3.14");
  EXPECT_TRUE(ctx.preedit.attributes.empty());
  EXPECT_EQ(ctx.aux.str, L"sie'zuoh'chuan=3.14");
}

TEST(ResponseParser, SerializedCandidatesAndCursor) {
  // The server emits one serialized candidate_info, not per-candidate keys.
  weasel::candidate_info sent;
  sent.candies = {weasel::ipc_text(L"候選甲"), weasel::ipc_text(L"候選乙")};
  sent.highlighted = 1;
  sent.current_page = 0;
  sent.total_pages = 1;
  std::wstringstream payload;
  boost::archive::text_woarchive archive(payload);
  archive << sent;

  std::wstring resp =
      L"action=commit,ctx\n"
      L"ctx.preedit=候選乙=3.14\n"
      L"ctx.preedit.cursor=0,3\n"
      L"ctx.cand=";
  resp.append(payload.str()).append(L"\n.\n");
  std::wstring commit;
  weasel::ipc_context ctx;
  weasel::ipc_status status;
  weasel::response_parser parser(&commit, &ctx, &status);
  EXPECT_TRUE(parser(resp.data(), static_cast<UINT>(resp.size())));
  EXPECT_TRUE(commit.empty());
  EXPECT_EQ(ctx.preedit.str, L"候選乙=3.14");
  ASSERT_EQ(1u, ctx.preedit.attributes.size());
  weasel::text_attribute attr0 = ctx.preedit.attributes[0];
  EXPECT_EQ(weasel::text_attribute_type::highlighted, attr0.type);
  EXPECT_EQ(0, attr0.range.start);
  EXPECT_EQ(3, attr0.range.end);
  EXPECT_TRUE(ctx.aux.empty());
  weasel::candidate_info& c = ctx.cinfo;
  ASSERT_EQ(2u, c.candies.size());
  EXPECT_EQ(c.candies[0].str, L"候選甲");
  EXPECT_EQ(c.candies[1].str, L"候選乙");
  EXPECT_EQ(1, c.highlighted);
  EXPECT_EQ(0, c.current_page);
  EXPECT_EQ(1, c.total_pages);
}

TEST(ResponseParser, ProtocolTerminator) {
  // Stop at the protocol terminator, even if the fixed buffer contains padding.
  WCHAR resp[] = L"action=noop\n.\nignored";
  std::wstring commit;
  weasel::ipc_context ctx;
  weasel::ipc_status status;
  weasel::response_parser parser(&commit, &ctx, &status);
  EXPECT_TRUE(parser(resp, static_cast<UINT>(wcslen(resp))));
  // An incomplete terminator must not be accepted.
  EXPECT_TRUE(!parser(resp, static_cast<UINT>(wcslen(L"action=noop\n."))));
}

TEST(ResponseParser, ActionActivationIsAdditiveAndInstanceLocal) {
  std::wstring commit = L"prior";
  weasel::ipc_context context;
  weasel::ipc_status status;
  weasel::response_parser parser(&commit, &context, &status);
  const auto parse = [&](std::wstring payload) {
    return parser(payload.data(), static_cast<UINT>(payload.size()));
  };
  EXPECT_TRUE(
      parse(L"commit=ignored\naction.extra=commit\n"
            L"commit=also ignored\naction=ctx,unknown,,ctx\n"
            L"ctx.preedit=working\naction=commit\n"
            L"commit.extra=ignored\ncommit=accepted\n.\n"));
  EXPECT_EQ(commit, L"accepted");
  EXPECT_EQ(context.preedit.str, L"working");
  // The legacy API retains enabled actions when the same parser is reused.
  EXPECT_TRUE(parse(L"ctx.aux=next\ncommit=second\n.\n"));
  EXPECT_EQ(commit, L"second");
  EXPECT_EQ(context.aux.str, L"next");
  std::wstring isolated = L"untouched";
  weasel::response_parser another(&isolated);
  std::wstring no_action = L"commit=ignored\n.\n";
  ASSERT_TRUE(another(no_action.data(), static_cast<UINT>(no_action.size())));
  EXPECT_EQ(isolated, L"untouched");
}

TEST(ResponseParser, OptionalDestinationsAndConfigExtensions) {
  // Without matching destinations, even malformed archives are ignored.
  weasel::response_parser ignored(nullptr);
  std::wstring missing = L"action=ctx,style\nctx.cand=bad\nstyle=bad\n.\n";
  EXPECT_TRUE(ignored(missing.data(), static_cast<UINT>(missing.size())));
  weasel::ipc_context context;
  weasel::ipc_config config;
  weasel::ui_style style;
  weasel::response_parser parser(nullptr, &context, nullptr, &config, &style);
  const auto parse = [&](std::wstring payload) {
    return parser(payload.data(), static_cast<UINT>(payload.size()));
  };
  for (unsigned mode = 0; mode <= 30; ++mode) {
    const auto payload =
        L"action=config\nconfig.inline_preedit=1\n"
        L"config.reserve_mark_space=1\n"
        L"config.discard_preedit_on_external_termination=1\n"
        L"config.independent_render_mode=" +
        std::to_wstring(mode) + L"\n.\n";
    ASSERT_TRUE(parse(payload)) << mode;
    const bool valid = (mode >= 1 && mode <= 10) || (mode >= 17 && mode <= 26);
    EXPECT_EQ(style.independent_render_mode, valid ? mode : 0u) << mode;
    EXPECT_TRUE(style.reserve_mark_space);
    EXPECT_TRUE(config.inline_preedit);
    EXPECT_TRUE(config.discard_preedit_on_external_termination);
  }
  ASSERT_TRUE(parse(L"config.inline_preedit=0\n.\n"));
  EXPECT_FALSE(style.reserve_mark_space);
  EXPECT_EQ(style.independent_render_mode, 0u);
  EXPECT_FALSE(config.inline_preedit);
  EXPECT_FALSE(config.discard_preedit_on_external_termination);
}

TEST(ResponseParser, ConcurrentIndependentParsers) {
  constexpr int thread_count = 12;
  constexpr int iterations = 200;
  std::barrier start(thread_count);
  std::atomic_bool ok{true};
  {
    std::vector<std::jthread> workers;
    for (int i = 0; i < thread_count; ++i) {
      workers.emplace_back([&, i] {
        start.arrive_and_wait();
        const auto expected = std::to_wstring(i);
        auto payload = L"action=status,ctx\nstatus.schema_id=" + expected +
                       L"\nctx.preedit=working\ncommit=ignored\n.\n";
        for (int n = 0; n < iterations; ++n) {
          weasel::ipc_context context;
          weasel::ipc_status status;
          std::wstring commit = L"unchanged";
          weasel::response_parser parser(&commit, &context, &status);
          if (!parser(payload.data(), static_cast<UINT>(payload.size())) ||
              status.schema_id != expected ||
              context.preedit.str != L"working" || commit != L"unchanged")
            ok.store(false);
        }
      });
    }
  }
  EXPECT_TRUE(ok.load());
}

TEST(PipeBuffer, CapacityAndOverflow) {
  // The writer must preserve the payload size and never overwrite the buffer.
  WCHAR buffer[5] = {0, 0, 0, 0, L'#'};
  weasel::PipeChannelBase::Stream stream(std::span{buffer, 4});
  stream << L"ab" << L"cd";
  EXPECT_TRUE(stream.good());
  EXPECT_EQ(stream.tellp(), std::streampos(4));
  EXPECT_EQ(std::wstring_view(buffer, 4), L"abcd");
  EXPECT_EQ(buffer[4], L'#');
  stream << L'e';
  EXPECT_TRUE(!stream.good());
  EXPECT_EQ(stream.tellp(), std::streampos(-1));
  EXPECT_EQ(buffer[4], L'#');
}
