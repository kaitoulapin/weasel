#include <gtest/gtest.h>
#include <boost/archive/text_woarchive.hpp>
#include "../support/boost_archive_oracle.h"
#include "archive_encoder.h"
#include <chrono>
#include <iostream>
#include <sstream>
#include <string>
#include <string_view>

import weasel.tsf.response_parser;
import weasel.tsf.archive;

namespace {
std::wstring Escape(std::wstring_view input) {
  std::wstringstream result;
  for (wchar_t ch : input) {
    switch (ch) {
      case L'\\':
        result << L"\\\\";
        break;
      case L'\n':
        result << L"\\n";
        break;
      case L'\t':
        result << L"\\t";
        break;
      default:
        result << ch;
        break;
    }
  }
  return result.str();
}

TEST(ResponseParity, ExistingClientParsesRealArchives) {
  const std::wstring text = L"\u4e00\U0001f600\\\t\n";
  const std::wstring schema = L"fixture";
  weasel::candidate_info sent;
  sent.candies = {weasel::ipc_text(Escape(text)), weasel::ipc_text(L"\u4f60")};
  sent.comments = {weasel::ipc_text(L"comment"), weasel::ipc_text(L"")};
  sent.labels = {weasel::ipc_text(L"1"), weasel::ipc_text(L"2")};
  sent.highlighted = 1;
  sent.current_page = 2;
  sent.is_last_page = true;
  std::wstringstream candidates_stream;
  boost::archive::text_woarchive candidates_archive(candidates_stream);
  candidates_archive << sent;
  std::wstring candidates;
  ASSERT_TRUE(weasel::test::encode_candidates(sent, candidates));
  EXPECT_EQ(candidates, candidates_stream.str());

  weasel::ui_style sent_style;
  sent_style.font_face = L"Segoe UI";
  sent_style.font_point = 17;
  sent_style.hilited_mark_color = 0x123456;
  std::wstringstream style_stream;
  boost::archive::text_woarchive style_archive(style_stream);
  style_archive << sent_style;
  std::wstring style;
  ASSERT_TRUE(weasel::test::encode_style(sent_style, style));
  EXPECT_EQ(style, style_stream.str());

  std::wstring response = L"action=commit,status,ctx,config,style\n";
  response.append(L"commit=")
      .append(Escape(text))
      .append(L"\n")
      .append(
          L"status.ascii_mode=0\nstatus.composing=1\nstatus.disabled=0\nstatus."
          L"full_shape=0\nstatus.schema_id=")
      .append(schema)
      .append(L"\nctx.preedit=")
      .append(Escape(text))
      .append(L"\nctx.preedit.cursor=0,3,3\nctx.cand=")
      .append(candidates)
      .append(L"\nconfig.inline_preedit=1\nconfig.reserve_mark_space=1\nstyle=")
      .append(style)
      .append(L"\n.\n");

  std::wstring commit;
  weasel::ipc_context context;
  weasel::ipc_status status;
  weasel::ipc_config config;
  weasel::ui_style received;
  weasel::response_parser parser(&commit, &context, &status, &config,
                                 &received);
  ASSERT_TRUE(parser(response.data(), static_cast<UINT>(response.size())));
  EXPECT_EQ(commit, text);
  EXPECT_EQ(context.preedit.str, text);
  ASSERT_EQ(context.preedit.attributes.size(), 1u);
  EXPECT_EQ(context.preedit.attributes[0].range.cursor, 3);
  sent.candies[0].str = text;
  EXPECT_EQ(context.cinfo, sent);
  EXPECT_EQ(status.schema_id, schema);
  EXPECT_TRUE(status.composing);
  EXPECT_TRUE(config.inline_preedit);
  EXPECT_EQ(received.font_face, sent_style.font_face);
  EXPECT_EQ(received.font_point, sent_style.font_point);
  EXPECT_EQ(received.hilited_mark_color, sent_style.hilited_mark_color);
  EXPECT_TRUE(received.reserve_mark_space);
}

TEST(ResponseParity, MalformedArchiveFailsWithoutReplacingDestination) {
  weasel::ipc_context context;
  context.cinfo.candies.emplace_back(L"previous");
  weasel::ui_style style;
  style.font_face = L"previous";
  weasel::response_parser parser(nullptr, &context, nullptr, nullptr, &style);
  std::wstring invalid_candidates = L"action=ctx\nctx.cand=invalid\n.\n";
  EXPECT_FALSE(parser(invalid_candidates.data(),
                      static_cast<UINT>(invalid_candidates.size())));
  ASSERT_EQ(context.cinfo.candies.size(), 1u);
  EXPECT_EQ(context.cinfo.candies.front().str, L"previous");
  std::wstring invalid_style = L"action=style\nstyle=invalid\n.\n";
  EXPECT_FALSE(
      parser(invalid_style.data(), static_cast<UINT>(invalid_style.size())));
  EXPECT_EQ(style.font_face, L"previous");
}

TEST(ResponseParity, DISABLED_FullResponseParsing) {
  weasel::candidate_info candidates;
  for (int i = 0; i < 9; ++i) {
    candidates.candies.emplace_back(L"候选词" + std::to_wstring(i));
    candidates.labels.emplace_back(std::to_wstring(i + 1));
    candidates.comments.emplace_back(L"comment");
  }
  weasel::ui_style style;
  style.font_face = L"Segoe UI";
  std::wstring cand_archive, style_archive;
  ASSERT_TRUE(weasel::test::encode_candidates(candidates, cand_archive));
  ASSERT_TRUE(weasel::test::encode_style(style, style_archive));
  for (bool include_style : {false, true}) {
    std::wstring payload = L"action=commit,status,ctx,config";
    if (include_style)
      payload.append(L",style");
    payload.append(
        L"\ncommit=\nstatus.composing=1\nstatus.ascii_mode=0\n"
        L"status.schema_id=fixture\nctx.preedit=typing\n"
        L"ctx.preedit.cursor=0,5,5\nctx.cand=");
    payload.append(cand_archive).append(L"\nconfig.inline_preedit=1\n");
    if (include_style)
      payload.append(L"style=").append(style_archive).append(L"\n");
    payload.append(L".\n");
    constexpr std::size_t iterations = 100000;
    std::size_t checksum{};
    bool ok = true;
    const auto begin = std::chrono::steady_clock::now();
    for (std::size_t i = 0; i < iterations; ++i) {
      std::wstring commit;
      weasel::ipc_context context;
      weasel::ipc_status status;
      weasel::ipc_config config;
      weasel::ui_style received;
      weasel::response_parser parser(&commit, &context, &status, &config,
                                     &received);
      ok &= parser(payload.data(), static_cast<UINT>(payload.size()));
      checksum +=
          context.cinfo.candies.size() + context.preedit.attributes.size();
    }
    const auto elapsed = std::chrono::steady_clock::now() - begin;
    EXPECT_TRUE(ok);
    EXPECT_EQ(checksum, iterations * 10);
    std::cout << (include_style ? "full" : "warm") << " response parse: "
              << std::chrono::duration<double, std::nano>(elapsed).count() /
                     iterations
              << " ns\n";
  }
}

}  // namespace
