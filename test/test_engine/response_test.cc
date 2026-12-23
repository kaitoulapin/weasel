#include <gtest/gtest.h>
#include <ResponseParser.h>
#include <boost/archive/text_woarchive.hpp>
#include "../boost_archive_oracle.h"
#include <weasel_engine_response.h>
#include <weasel_archive.h>
#include <chrono>
#include <iostream>
#include <sstream>
#include <string>
#include <string_view>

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

std::pair<std::wstring, std::wstring> Legacy(const WeaselResponseView& view) {
  std::wstring header = L"action=", body;
  body.reserve(4096);
  const auto raw = [](WeaselWideText text) {
    return text.data ? std::wstring_view(text.data, text.len)
                     : std::wstring_view();
  };
  const auto field = [&](const wchar_t* key, std::wstring_view value) {
    body.append(key).append(value).append(L"\n");
  };
  if (view.commit.data) {
    header.append(L"commit,");
    field(L"commit=", Escape(raw(view.commit)));
  }
  if (view.schema.data) {
    header.append(L"status,");
    field(L"status.ascii_mode=", view.status_flags & 1 ? L"1" : L"0");
    field(L"status.composing=", view.status_flags & 2 ? L"1" : L"0");
    field(L"status.disabled=", view.status_flags & 4 ? L"1" : L"0");
    field(L"status.full_shape=", view.status_flags & 8 ? L"1" : L"0");
    field(L"status.schema_id=", raw(view.schema));
  }
  if (view.context_action)
    header.append(L"ctx,");
  if (view.preedit.data) {
    body.append(L"ctx.preedit=")
        .append(Escape(raw(view.preedit)))
        .append(raw(view.suffix))
        .append(L"\n");
    if (view.cursor_present) {
      body.append(L"ctx.preedit.cursor=")
          .append(std::to_wstring(view.cursor[0]))
          .append(L",")
          .append(std::to_wstring(view.cursor[1]))
          .append(L",")
          .append(std::to_wstring(view.cursor[2]))
          .append(L"\n");
    }
  }
  if (view.candidates.data)
    field(L"ctx.cand=", raw(view.candidates));
  header.append(L"config");
  field(L"config.inline_preedit=", view.inline_preedit ? L"1" : L"0");
  field(L"config.reserve_mark_space=", view.reserve_mark_space ? L"1" : L"0");
  if (view.style.data) {
    header.append(L",style");
    field(L"style=", raw(view.style));
  }
  header.append(L"\n");
  body.append(L".\n");
  return {std::move(header), std::move(body)};
}

TEST(ResponseParity, AllPresenceFlagsAndUtf16) {
  using weasel::engine::WideText;
  const std::wstring commit = L"\u4e00\U0001f600\\\t\n";
  const std::wstring schema = L"fixture";
  const std::wstring preedit = L"ni\U0001f600\n\t\\";
  const std::wstring suffix = L"  [ *1\u4f60  ]";
  const std::wstring candidates = L"22 serialization::archive\n 1 0 0";
  const std::wstring style = L"22 serialization::archive 1 0 0";
  const std::wstring empty;
  for (unsigned mask = 0; mask < 256; ++mask) {
    for (unsigned flags = 0; flags < 16; ++flags) {
      WeaselResponseView view{};
      if (mask & 1)
        view.commit = WideText(mask & 128 ? empty : commit);
      if (mask & 2)
        view.schema = WideText(schema);
      if (mask & 4)
        view.preedit = WideText(preedit);
      if (mask & 8)
        view.suffix = WideText(suffix);
      if (mask & 16)
        view.candidates = WideText(candidates);
      if (mask & 32)
        view.style = WideText(style);
      view.context_action = !!(mask & 4);
      view.cursor_present = !!(mask & 64);
      view.cursor[0] = 0;
      view.cursor[1] = 4;
      view.cursor[2] = 4;
      view.status_flags = flags;
      view.inline_preedit = !!(mask & 32);
      view.reserve_mark_space = !!(mask & 16);
      std::wstring header, body;
      ASSERT_TRUE(weasel::engine::EncodeResponse(view, header, body));
      EXPECT_EQ(std::make_pair(header, body), Legacy(view))
          << "mask=" << mask << " flags=" << flags;
    }
  }
}

TEST(ResponseParity, ExistingClientParsesRealArchives) {
  using weasel::engine::WideText;
  const std::wstring text = L"\u4e00\U0001f600\\\t\n";
  const std::wstring schema = L"fixture";
  weasel::CandidateInfo sent;
  sent.candies = {weasel::Text(Escape(text)), weasel::Text(L"\u4f60")};
  sent.comments = {weasel::Text(L"comment"), weasel::Text(L"")};
  sent.labels = {weasel::Text(L"1"), weasel::Text(L"2")};
  sent.highlighted = 1;
  sent.currentPage = 2;
  sent.is_last_page = true;
  std::wstringstream candidates_stream;
  boost::archive::text_woarchive candidates_archive(candidates_stream);
  candidates_archive << sent;
  std::wstring candidates;
  ASSERT_TRUE(weasel::archive::EncodeCandidates(sent, candidates));
  EXPECT_EQ(candidates, candidates_stream.str());

  weasel::UIStyle sent_style;
  sent_style.font_face = L"Segoe UI";
  sent_style.font_point = 17;
  sent_style.hilited_mark_color = 0x123456;
  std::wstringstream style_stream;
  boost::archive::text_woarchive style_archive(style_stream);
  style_archive << sent_style;
  std::wstring style;
  ASSERT_TRUE(weasel::archive::EncodeStyle(sent_style, style));
  EXPECT_EQ(style, style_stream.str());

  WeaselResponseView view{};
  view.commit = WideText(text);
  view.schema = WideText(schema);
  view.preedit = WideText(text);
  view.context_action = true;
  view.status_flags = 2;
  view.cursor_present = true;
  view.cursor[1] = 3;
  view.cursor[2] = 3;
  view.candidates = WideText(candidates);
  view.style = WideText(style);
  view.inline_preedit = true;
  view.reserve_mark_space = true;
  std::wstring response, body;
  ASSERT_TRUE(weasel::engine::EncodeResponse(view, response, body));
  response.append(body);

  std::wstring commit;
  weasel::Context context;
  weasel::Status status;
  weasel::Config config;
  weasel::UIStyle received;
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
  weasel::Context context;
  context.cinfo.candies.emplace_back(L"previous");
  weasel::UIStyle style;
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

TEST(ResponseParity, FramingBenchmark) {
  using weasel::engine::WideText;
  const std::wstring schema = L"fixture", preedit = L"ni hao";
  const std::wstring candidates = L"22 serialization::archive 1 0 0 1 0 0 0 5";
  WeaselResponseView view{};
  view.schema = WideText(schema);
  view.preedit = WideText(preedit);
  view.context_action = true;
  view.cursor_present = true;
  view.cursor[2] = 6;
  view.candidates = WideText(candidates);
  view.status_flags = 2;
  view.inline_preedit = true;
  constexpr int iterations = 100000;
  const auto run = [&](auto&& encode) {
    size_t total = 0;
    const auto begin = std::chrono::steady_clock::now();
    for (int i = 0; i < iterations; ++i) {
      view.cursor[1] = i % 7;
      auto result = encode();
      total += result.first.size() + result.second.size();
    }
    const auto elapsed = std::chrono::steady_clock::now() - begin;
    return std::make_pair(
        std::chrono::duration<double, std::nano>(elapsed).count() / iterations,
        total);
  };
  const auto a = run([&] { return Legacy(view); });
  const auto b = run([&] {
    std::wstring header, body;
    EXPECT_TRUE(weasel::engine::EncodeResponse(view, header, body));
    return std::make_pair(std::move(header), std::move(body));
  });
  EXPECT_EQ(a.second, b.second);
  std::cout << "response framing: C++ " << a.first << " ns, Rust " << b.first
            << " ns\n";
}
}  // namespace
