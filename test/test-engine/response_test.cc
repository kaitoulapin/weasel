#include <gtest/gtest.h>
#include <boost/archive/text_woarchive.hpp>
#include "../boost_archive_oracle.h"
#include <ipc/archive_reader.h>
#include "archive_encoder.h"
#include <sstream>
#include <string>
#include <string_view>

import weasel.tsf.response_parser;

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
  weasel::ResponseParser parser(&commit, &context, &status, &config, &received);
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
  weasel::ResponseParser parser(nullptr, &context, nullptr, nullptr, &style);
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

}  // namespace
