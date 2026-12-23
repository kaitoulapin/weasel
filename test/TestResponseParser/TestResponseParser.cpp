// TestResponseParser.cpp : Defines the entry point for the console application.
//

#include "stdafx.h"
#include <boost/archive/text_woarchive.hpp>
#include <boost/detail/lightweight_test.hpp>
#include <PipeChannel.h>
#include <ResponseParser.h>
#include <sstream>
#include <string>
#include <string_view>

void test_1() {
  WCHAR resp[] = L"action=noop\n.\n";
  DWORD len = wcslen(resp);
  std::wstring commit;
  weasel::Context ctx;
  weasel::Status status;
  weasel::ResponseParser parser(&commit, &ctx, &status);
  BOOST_TEST(parser(resp, len));
  BOOST_TEST(commit.empty());
  BOOST_TEST(ctx.empty());
}

void test_2() {
  WCHAR resp[] =
      L"action=commit\n"
      L"commit=教這句話上屏=3.14\n.\n";
  DWORD len = wcslen(resp);
  std::wstring commit;
  weasel::Context ctx;
  weasel::Status status;
  ctx.aux.str = L"從前的值";
  weasel::ResponseParser parser(&commit, &ctx, &status);
  BOOST_TEST(parser(resp, len));
  BOOST_TEST(commit == L"教這句話上屏=3.14");
  BOOST_TEST(ctx.preedit.empty());
  BOOST_TEST(ctx.aux.str == L"從前的值");
  BOOST_TEST(ctx.cinfo.candies.empty());
}

void test_3() {
  WCHAR resp[] =
      L"action=ctx\n"
      L"ctx.preedit=寫作串=3.14\n"
      L"ctx.aux=sie'zuoh'chuan=3.14\n.\n";
  DWORD len = wcslen(resp);
  std::wstring commit;
  weasel::Context ctx;
  weasel::Status status;
  weasel::ResponseParser parser(&commit, &ctx, &status);
  BOOST_TEST(parser(resp, len));
  BOOST_TEST(commit.empty());
  BOOST_TEST(ctx.preedit.str == L"寫作串=3.14");
  BOOST_TEST(ctx.preedit.attributes.empty());
  BOOST_TEST(ctx.aux.str == L"sie'zuoh'chuan=3.14");
}

void test_4() {
  // The server emits one serialized CandidateInfo, not per-candidate keys.
  weasel::CandidateInfo sent;
  sent.candies = {weasel::Text(L"候選甲"), weasel::Text(L"候選乙")};
  sent.highlighted = 1;
  sent.currentPage = 0;
  sent.totalPages = 1;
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
  weasel::Context ctx;
  weasel::Status status;
  weasel::ResponseParser parser(&commit, &ctx, &status);
  BOOST_TEST(parser(resp.data(), static_cast<UINT>(resp.size())));
  BOOST_TEST(commit.empty());
  BOOST_TEST(ctx.preedit.str == L"候選乙=3.14");
  BOOST_TEST_EQ(1u, ctx.preedit.attributes.size());
  if (ctx.preedit.attributes.size() != 1)
    return;
  weasel::TextAttribute attr0 = ctx.preedit.attributes[0];
  BOOST_TEST_EQ(weasel::HIGHLIGHTED, attr0.type);
  BOOST_TEST_EQ(0, attr0.range.start);
  BOOST_TEST_EQ(3, attr0.range.end);
  BOOST_TEST(ctx.aux.empty());
  weasel::CandidateInfo& c = ctx.cinfo;
  BOOST_TEST_EQ(2u, c.candies.size());
  if (c.candies.size() != 2)
    return;
  BOOST_TEST(c.candies[0].str == L"候選甲");
  BOOST_TEST(c.candies[1].str == L"候選乙");
  BOOST_TEST_EQ(1, c.highlighted);
  BOOST_TEST_EQ(0, c.currentPage);
  BOOST_TEST_EQ(1, c.totalPages);
}

void test_buffer_boundaries() {
  // Stop at the protocol terminator, even if the fixed buffer contains padding.
  WCHAR resp[] = L"action=noop\n.\nignored";
  std::wstring commit;
  weasel::Context ctx;
  weasel::Status status;
  weasel::ResponseParser parser(&commit, &ctx, &status);
  BOOST_TEST(parser(resp, static_cast<UINT>(wcslen(resp))));
  // An incomplete terminator must not be accepted.
  BOOST_TEST(!parser(resp, static_cast<UINT>(wcslen(L"action=noop\n."))));

  // The writer must preserve the payload size and never overwrite the buffer.
  WCHAR buffer[5] = {0, 0, 0, 0, L'#'};
  weasel::PipeChannelBase::Stream stream(std::span{buffer, 4});
  stream << L"ab" << L"cd";
  BOOST_TEST(stream.good());
  BOOST_TEST(stream.tellp() == std::streampos(4));
  BOOST_TEST(std::wstring_view(buffer, 4) == L"abcd");
  BOOST_TEST(buffer[4] == L'#');
  stream << L'e';
  BOOST_TEST(!stream.good());
  BOOST_TEST(stream.tellp() == std::streampos(-1));
  BOOST_TEST(buffer[4] == L'#');
}

void test_pipe_lifecycle();
void test_pipe_shutdown_reply();
void test_native_message_loop();
void test_com_ownership();

int _tmain(int argc, _TCHAR* argv[]) {
  test_1();
  test_2();
  test_3();
  test_4();
  test_buffer_boundaries();
  test_pipe_lifecycle();
  test_pipe_shutdown_reply();
  test_native_message_loop();
  test_com_ownership();

  return boost::report_errors();
}
