#include <windows.h>
#include <boost/archive/text_woarchive.hpp>
#include "../boost_archive_oracle.h"
#include <gtest/gtest.h>
#include <PipeChannel.h>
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
  weasel::ResponseParser parser(&commit, &ctx, &status);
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
  weasel::ResponseParser parser(&commit, &ctx, &status);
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
  weasel::ResponseParser parser(&commit, &ctx, &status);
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
  weasel::ResponseParser parser(&commit, &ctx, &status);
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
  weasel::ResponseParser parser(&commit, &ctx, &status);
  EXPECT_TRUE(parser(resp, static_cast<UINT>(wcslen(resp))));
  // An incomplete terminator must not be accepted.
  EXPECT_TRUE(!parser(resp, static_cast<UINT>(wcslen(L"action=noop\n."))));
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
