#include <gtest/gtest.h>
#include <weasel_archive.h>
#include <boost/archive/text_woarchive.hpp>
#include <chrono>
#include <iostream>
#include <limits>
#include <sstream>
#include <type_traits>

namespace {
template <typename T>
std::wstring Legacy(const T& value) {
  std::wstringstream stream;
  boost::archive::text_woarchive archive(stream);
  archive << value;
  return stream.str();
}

weasel::Text Item(int i, int attributes) {
  const std::wstring strings[] = {L"", L" ", L"\u4e00\U0001f600\\\t\n",
                                  std::wstring(L"A\0B", 3), L"123 0 0 456"};
  weasel::Text text(strings[i % 5]);
  for (int n = 0; n < attributes; ++n) {
    weasel::TextAttribute attr(n, n + 1, weasel::HIGHLIGHTED);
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
          weasel::CandidateInfo value;
          value.currentPage = n;
          value.totalPages = -m;
          value.highlighted = k - 1;
          value.is_last_page = flags & 1;
          for (int i = 0; i < n; ++i)
            value.candies.push_back(Item(i, flags & 1 ? i + 1 : 0));
          for (int i = 0; i < m; ++i)
            value.comments.push_back(Item(i + 1, flags & 2 ? i + 1 : 0));
          for (int i = 0; i < k; ++i)
            value.labels.push_back(Item(i + 2, flags & 4 ? i + 1 : 0));
          std::wstring actual;
          ASSERT_TRUE(weasel::archive::EncodeCandidates(value, actual));
          EXPECT_EQ(actual, Legacy(value))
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
    weasel::UIStyle value;
    int index = 0;
#define ARCHIVE_FIELD(name) Assign(value.name, index++, sample);
#include <weasel_style_archive_fields.inc>
#undef ARCHIVE_FIELD
    value.antialias_mode =
        sample % 2 ? weasel::UIStyle::FORCE_DWORD : weasel::UIStyle::GRAYSCALE;
    value.text_color = std::numeric_limits<int>::min();
    value.back_color = std::numeric_limits<int>::max();
    value.reserve_mark_space = sample % 2;  // not part of the archive
    std::wstring actual;
    ASSERT_TRUE(weasel::archive::EncodeStyle(value, actual));
    EXPECT_EQ(actual, Legacy(value)) << "sample " << sample;
  }
}

TEST(ArchiveParity, CandidateAndStyleBenchmarks) {
  weasel::CandidateInfo candidates;
  for (int i = 0; i < 9; ++i) {
    candidates.candies.emplace_back(L"\u5019\u9009\u8bcd" + std::to_wstring(i));
    candidates.comments.emplace_back(L"comment");
    candidates.labels.emplace_back(std::to_wstring(i + 1));
  }
  weasel::UIStyle style;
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
    EXPECT_TRUE(weasel::archive::EncodeCandidates(value, result));
    return result;
  });
  const auto legacy_style =
      run(style, [](const auto& value) { return Legacy(value); });
  const auto rust_style = run(style, [](const auto& value) {
    std::wstring result;
    EXPECT_TRUE(weasel::archive::EncodeStyle(value, result));
    return result;
  });
  EXPECT_EQ(legacy_candidates.second, rust_candidates.second);
  EXPECT_EQ(legacy_style.second, rust_style.second);
  std::cout << "Candidate archive: Boost " << legacy_candidates.first
            << " ns, Rust " << rust_candidates.first << " ns\n"
            << "Style archive: Boost " << legacy_style.first << " ns, Rust "
            << rust_style.first << " ns\n";
}
}  // namespace
