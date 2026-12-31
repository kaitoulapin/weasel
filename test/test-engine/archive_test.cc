#include <gtest/gtest.h>
#include "archive_encoder.h"
#include "archive_rust_adapter.h"
#include <weasel_style_bridge.h>
#include <boost/archive/text_woarchive.hpp>
#include <boost/archive/text_wiarchive.hpp>
#include "../support/boost_archive_oracle.h"
#include <chrono>
#include <iostream>
#include <limits>
#include <sstream>
#include <type_traits>

import weasel.style.snapshot;
import weasel.tsf.archive;

namespace {
template <typename T>
std::wstring Legacy(const T& value) {
  std::wstringstream stream;
  boost::archive::text_woarchive archive(stream);
  archive << value;
  return stream.str();
}

weasel::ipc_text Item(int i, int attributes) {
  const std::wstring strings[] = {L"", L" ", L"\u4e00\U0001f600\\\t\n",
                                  std::wstring(L"A\0B", 3), L"123 0 0 456"};
  weasel::ipc_text text(strings[i % 5]);
  for (int n = 0; n < attributes; ++n) {
    weasel::text_attribute attr(n, n + 1,
                                weasel::text_attribute_type::highlighted);
    attr.range.cursor = n - 1;
    text.attributes.push_back(attr);
  }
  return text;
}

TEST(ArchiveParity, AllVectorAndClassRegistrationCombinations) {
  for (int n = 0; n < 4; ++n) {
    for (int m = 0; m < 4; ++m) {
      for (int k = 0; k < 4; ++k) {
        for (int flags = 0; flags < 8; ++flags) {
          weasel::candidate_info value;
          value.current_page = n;
          value.total_pages = -m;
          value.highlighted = k - 1;
          value.is_last_page = flags & 1;
          for (int i = 0; i < n; ++i)
            value.candies.push_back(Item(i, flags & 1 ? i + 1 : 0));
          for (int i = 0; i < m; ++i)
            value.comments.push_back(Item(i + 1, flags & 2 ? i + 1 : 0));
          for (int i = 0; i < k; ++i)
            value.labels.push_back(Item(i + 2, flags & 4 ? i + 1 : 0));
          std::wstring actual;
          ASSERT_TRUE(weasel::test::encode_candidates(value, actual));
          const auto legacy = Legacy(value);
          weasel::candidate_info decoded;
          weasel::candidate_info native_oracle;
          ASSERT_TRUE(
              weasel::archive::decode_candidates(legacy, native_oracle));
          EXPECT_EQ(native_oracle, value);
          ASSERT_TRUE(weasel::test::archive_rust_adapter::DecodeCandidates(
              legacy, decoded));
          EXPECT_EQ(decoded, value);
          ASSERT_TRUE(weasel::test::archive_rust_adapter::DecodeCandidates(
              actual, decoded));
          EXPECT_EQ(decoded, value);
          EXPECT_EQ(actual, legacy)
              << "groups " << n << ", " << m << ", " << k << " flags " << flags;
        }
      }
    }
  }
}

template <typename T>
void Assign(T& value, int i, int sample) {
  if constexpr (std::is_same_v<T, bool>)
    value = (i + sample) % 2 != 0;
  else if constexpr (std::is_enum_v<T>)
    value = static_cast<T>((i + sample) % 2);
  else if constexpr (std::is_same_v<T, int>)
    value = (i % 2 ? -1 : 1) * (i * 101 + sample);
  else
    value =
        sample % 3 == 0 ? L"" : L" \u4e00\U0001f600\\\n " + std::to_wstring(i);
}

TEST(ArchiveParity, EveryStyleFieldAndSignedColors) {
  for (int sample = 0; sample < 32; ++sample) {
    weasel::ui_style value;
    int index = 0;
#define ARCHIVE_FIELD(name) Assign(value.name, index++, sample);
#include "../../weasel-rs/weasel-core/archive-fields.inc"
#undef ARCHIVE_FIELD
    value.antialias_mode =
        sample % 5 == 4
            ? weasel::ui_style::anti_alias_mode::force_dword
            : static_cast<weasel::ui_style::anti_alias_mode>(sample % 5);
    value.hover_type = static_cast<weasel::ui_style::hover_mode>(sample % 3);
    value.preedit_type =
        static_cast<weasel::ui_style::preedit_mode>(sample % 3);
    value.align_type =
        static_cast<weasel::ui_style::layout_alignment>(sample % 3);
    value.layout_type = static_cast<weasel::ui_style::layout_kind>(sample % 6);
    value.text_color = std::numeric_limits<int>::min();
    value.back_color = std::numeric_limits<int>::max();
    value.reserve_mark_space = sample % 2;  // not part of the archive
    std::wstring actual;
    ASSERT_TRUE(weasel::test::encode_style(value, actual));
    const auto legacy = Legacy(value);
    EXPECT_EQ(actual, legacy) << "sample " << sample;
    auto snapshot = weasel::style_data::capture_style(value);
    std::wstring snapshot_archive;
    ASSERT_TRUE(
        weasel::test::encode_style_snapshot(snapshot, snapshot_archive));
    EXPECT_EQ(snapshot_archive, legacy);
    const auto projected = weasel::style_data::render_style(snapshot);
#define ARCHIVE_FIELD(name) EXPECT_EQ(projected.name, value.name) << #name;
#include "../../weasel-rs/weasel-core/archive-fields.inc"
#undef ARCHIVE_FIELD
    EXPECT_EQ(projected.reserve_mark_space, value.reserve_mark_space);
    auto copy = weasel::style_data::clone_style(snapshot);
    copy.values.font_point += 1;
    EXPECT_NE(copy.values.font_point, snapshot.values.font_point);
    weasel::ui_style decoded;
    weasel::ui_style native_oracle;
    ASSERT_TRUE(weasel::archive::decode_style(legacy, native_oracle));
#define ARCHIVE_FIELD(name) EXPECT_EQ(native_oracle.name, value.name) << #name;
#include "../../weasel-rs/weasel-core/archive-fields.inc"
#undef ARCHIVE_FIELD
    decoded.reserve_mark_space = true;
    ASSERT_TRUE(
        weasel::test::archive_rust_adapter::DecodeStyle(legacy, decoded));
#define ARCHIVE_FIELD(name) EXPECT_EQ(decoded.name, value.name) << #name;
#include "../../weasel-rs/weasel-core/archive-fields.inc"
#undef ARCHIVE_FIELD
    EXPECT_TRUE(decoded.reserve_mark_space);
    decoded.reserve_mark_space = false;
    ASSERT_TRUE(
        weasel::test::archive_rust_adapter::DecodeStyle(actual, decoded));
#define ARCHIVE_FIELD(name) EXPECT_EQ(decoded.name, value.name) << #name;
#include "../../weasel-rs/weasel-core/archive-fields.inc"
#undef ARCHIVE_FIELD
    EXPECT_FALSE(decoded.reserve_mark_space);
  }
}

TEST(ArchiveParity, CandidateAndStyleBenchmarks) {
  weasel::candidate_info candidates;
  for (int i = 0; i < 9; ++i) {
    candidates.candies.emplace_back(L"\u5019\u9009\u8bcd" + std::to_wstring(i));
    candidates.comments.emplace_back(L"comment");
    candidates.labels.emplace_back(std::to_wstring(i + 1));
  }
  weasel::ui_style style;
  style.font_face = L"Segoe UI";
  style.label_font_face = L"Segoe UI";
  style.comment_font_face = L"Segoe UI";
  style.font_point = 18;
  constexpr size_t iterations = 20000;
  const auto run = [&](auto& value, auto&& encode) {
    size_t total = 0;
    const auto begin = std::chrono::steady_clock::now();
    for (size_t i = 0; i < iterations; ++i)
      total += encode(value).size();
    const auto elapsed = std::chrono::steady_clock::now() - begin;
    return std::make_pair(
        std::chrono::duration<double, std::nano>(elapsed).count() / iterations,
        total);
  };
  const auto legacy_candidates =
      run(candidates, [](const auto& value) { return Legacy(value); });
  const auto rust_candidates = run(candidates, [](const auto& value) {
    std::wstring result;
    EXPECT_TRUE(weasel::test::encode_candidates(value, result));
    return result;
  });
  const auto legacy_style =
      run(style, [](const auto& value) { return Legacy(value); });
  const auto rust_style = run(style, [](const auto& value) {
    std::wstring result;
    EXPECT_TRUE(weasel::test::encode_style(value, result));
    return result;
  });
  EXPECT_EQ(legacy_candidates.second, rust_candidates.second);
  EXPECT_EQ(legacy_style.second, rust_style.second);
  std::cout << "Candidate archive: Boost " << legacy_candidates.first
            << " ns, Rust " << rust_candidates.first << " ns\n"
            << "Style archive: Boost " << legacy_style.first << " ns, Rust "
            << rust_style.first << " ns\n";
}

TEST(ArchiveParity, CompatibleArchiveVersions) {
  // The version field does not affect metadata for these fixed schemas.
  // Verify the supported headers with Boost's own backward-compatible reader.
  weasel::candidate_info original;
  original.candies.push_back(Item(2, 2));
  original.comments.push_back(Item(3, 0));
  auto payload = Legacy(original);
  const auto version_pos =
      std::wstring_view(L"22 serialization::archive ").size();
  ASSERT_EQ(payload.substr(version_pos, 2), L"20");
  for (int version : {18, 19, 20}) {
    payload.replace(version_pos, 2, std::to_wstring(version));
    std::wstringstream stream(payload);
    boost::archive::text_wiarchive archive(stream);
    weasel::candidate_info legacy, decoded;
    archive >> legacy;
    ASSERT_TRUE(
        weasel::test::archive_rust_adapter::DecodeCandidates(payload, decoded));
    EXPECT_EQ(decoded, legacy);
    EXPECT_EQ(decoded, original);
  }
}

TEST(ArchiveParity, InvalidPayloadsLeaveDestinationUnchanged) {
  weasel::candidate_info original;
  original.candies.push_back(Item(2, 2));
  original.highlighted = 1;
  auto decoded = original;
  const auto good = Legacy(original);
  for (size_t i = 0; i < good.size(); ++i) {
    EXPECT_FALSE(weasel::test::archive_rust_adapter::DecodeCandidates(
        std::wstring_view(good).substr(0, i), decoded))
        << i;
    EXPECT_EQ(decoded, original);
  }
  for (const auto& malformed : {
           L"22 serialization::archive 99 0 0 0 0 0 0",
           L"22 serialization::archive 20 1 0 0 0 0 0",
           L"22 serialization::archive 20 0 0 2147483648 0 0 0",
           L"22 serialization::archive 20 0 0 -2147483649 0 0 0",
           L"22 serialization::archive 20 0 0 0 0 0 2",
           L"22 serialization::archive 20 0 0 0 0 0 0 0 0 "
           L"999999999999999999999 0",
           L"22 serialization::archive 20 0 0 0 0 0 0 0 0 1 0 0 0 9999999999 x",
       }) {
    EXPECT_FALSE(weasel::archive::decode_candidates(malformed, decoded));
    EXPECT_EQ(decoded, original);
    EXPECT_FALSE(weasel::test::archive_rust_adapter::DecodeCandidates(malformed,
                                                                      decoded));
    EXPECT_EQ(decoded, original);
  }
  EXPECT_FALSE(weasel::test::archive_rust_adapter::DecodeCandidates(
      good + L" junk", decoded));
  EXPECT_EQ(decoded, original);

  weasel::ui_style style;
  style.font_face = L"Existing font";
  style.reserve_mark_space = true;
  weasel::ui_style sent;
  sent.font_face = L"New font";
  const auto style_payload = Legacy(sent);
  for (size_t i = 0; i < style_payload.size(); ++i) {
    EXPECT_FALSE(weasel::test::archive_rust_adapter::DecodeStyle(
        std::wstring_view(style_payload).substr(0, i), style))
        << i;
    EXPECT_EQ(style.font_face, L"Existing font");
    EXPECT_TRUE(style.reserve_mark_space);
  }
  EXPECT_FALSE(weasel::test::archive_rust_adapter::DecodeStyle(
      style_payload + L" 99", style));
  EXPECT_EQ(style.font_face, L"Existing font");
  EXPECT_TRUE(style.reserve_mark_space);
}

TEST(ArchiveParity, CandidateAndStyleDecodeBenchmarks) {
  weasel::candidate_info candidates;
  for (int i = 0; i < 9; ++i) {
    candidates.candies.emplace_back(L"\u5019\u9009\u8bcd" + std::to_wstring(i));
    candidates.comments.emplace_back(L"comment");
    candidates.labels.emplace_back(std::to_wstring(i + 1));
  }
  weasel::ui_style style;
  style.font_face = style.label_font_face = style.comment_font_face =
      L"Segoe UI";
  style.font_point = 18;
  constexpr size_t iterations = 20000;
  const auto run = [&]<typename T>(const T& original, auto decode,
                                   auto observe) {
    const auto payload = Legacy(original);
    const auto measure = [&](auto operation) {
      size_t checksum = 0;
      bool ok = true;
      const auto begin = std::chrono::steady_clock::now();
      for (size_t i = 0; i < iterations; ++i) {
        T value;
        ok &= operation(payload, value);
        checksum += observe(value);
      }
      const auto elapsed = std::chrono::steady_clock::now() - begin;
      EXPECT_TRUE(ok);
      return std::pair{
          std::chrono::duration<double, std::nano>(elapsed).count() /
              iterations,
          checksum};
    };
    const auto old = measure([](const auto& payload, T& result) {
      std::wstringstream stream(payload);
      boost::archive::text_wiarchive archive(stream);
      archive >> result;
      return true;
    });
    const auto native = measure(decode);
    EXPECT_EQ(native.second, old.second);
    EXPECT_EQ(native.second, iterations * observe(original));
    return std::pair{old.first, native.first};
  };
  const auto c =
      run(candidates, weasel::test::archive_rust_adapter::DecodeCandidates,
          [](const auto& value) { return value.candies.size(); });
  const auto s = run(style, weasel::test::archive_rust_adapter::DecodeStyle,
                     [](const auto& value) { return value.font_face.size(); });
  const auto c_oracle =
      run(candidates, weasel::archive::decode_candidates,
          [](const auto& value) { return value.candies.size(); });
  const auto s_oracle =
      run(style, weasel::archive::decode_style,
          [](const auto& value) { return value.font_face.size(); });
  std::cout << "Candidate decode: Boost " << c.first << " ns, C++23 "
            << c_oracle.second << " ns, Rust bridge " << c.second
            << " ns\nStyle decode: Boost " << s.first << " ns, C++23 "
            << s_oracle.second << " ns, Rust bridge " << s.second << " ns\n";
}

TEST(ArchiveParity, InvalidAndUnpairedUtf16Differential) {
  weasel::candidate_info value{};
  value.candies.emplace_back(
      std::wstring{wchar_t(0xd800), L'\0', L' ', wchar_t(0xdc00)});
  value.comments.emplace_back(L"\ttrail  ");
  const auto payload = Legacy(value);
  const auto compare = [&](std::wstring_view input) {
    auto native = value;
    auto replacement = value;
    const bool old_ok = weasel::archive::decode_candidates(input, native);
    const bool new_ok = weasel::test::archive_rust_adapter::DecodeCandidates(
        input, replacement);
    EXPECT_EQ(old_ok, new_ok);
    EXPECT_EQ(native, replacement);
  };
  // Every truncation and every single-unit perturbation, including delimiter
  // and signed-number changes, must retain the old decoder contract.
  for (size_t i = 0; i <= payload.size(); ++i) {
    SCOPED_TRACE(i);
    compare(std::wstring_view(payload).substr(0, i));
    if (i < payload.size()) {
      auto mutated = payload;
      mutated[i] = L'9';
      compare(mutated);
      mutated[i] = L' ';
      compare(mutated);
    }
  }
}
}  // namespace
