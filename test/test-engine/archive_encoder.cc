#include "archive_encoder.h"
#include <weasel_style_bridge.h>
#include <array>
#include <cstdint>
#include <vector>

import weasel.style.snapshot;

namespace {
struct wide {
  const wchar_t* data;
  size_t len;
};
struct attribute {
  int32_t start, end, cursor, kind;
};
struct text_view {
  wide text;
  const attribute* attributes;
  size_t attribute_count;
};
struct group {
  const text_view* data;
  size_t len;
};
struct candidates_view {
  int32_t current_page, total_pages, highlighted, is_last_page;
  group candies, comments, labels;
};
using output_callback = int (*)(void*, const wchar_t*, size_t);
extern "C" int weasel_archive_encode_candidates(const candidates_view*,
                                                void*,
                                                output_callback);
extern "C" int weasel_archive_encode_style(const weasel::style_data::Style*,
                                           void*,
                                           output_callback);
static_assert(sizeof(wchar_t) == sizeof(uint16_t));
static_assert(sizeof(int) == sizeof(int32_t));

wide view(const std::wstring& value) {
  return {value.data(), value.size()};
}

int copy_output(void* context, const wchar_t* text, size_t len) noexcept {
  try {
    static_cast<std::wstring*>(context)->assign(text, len);
    return 1;
  } catch (...) {
    // Never allow a native exception to cross a Rust stack frame.
    return 0;
  }
}

// A single reservation for each of the two arrays keeps all view pointers
// stable even when the source contains text attributes.
struct candidate_views {
  std::vector<text_view> text;
  std::vector<attribute> attributes;

  explicit candidate_views(const weasel::candidate_info& value) {
    size_t count = 0, attr_count = 0;
    for (const auto* group : {&value.candies, &value.comments, &value.labels}) {
      count += group->size();
      for (const auto& item : *group)
        attr_count += item.attributes.size();
    }
    text.reserve(count);
    attributes.reserve(attr_count);
  }
  group add(const std::vector<weasel::ipc_text>& items) {
    const auto start = text.size();
    for (const auto& item : items) {
      const auto attr_start = attributes.size();
      for (const auto& attr : item.attributes) {
        attributes.push_back({attr.range.start, attr.range.end,
                              attr.range.cursor,
                              static_cast<int32_t>(attr.type)});
      }
      text.push_back(
          {view(item.str),
           item.attributes.empty() ? nullptr : attributes.data() + attr_start,
           item.attributes.size()});
    }
    return {items.empty() ? nullptr : text.data() + start, items.size()};
  }
};
}  // namespace

bool weasel::test::encode_candidates(const candidate_info& value,
                                     std::wstring& result) {
  candidate_views views(value);
  const candidates_view input{
      value.current_page,       value.total_pages,
      value.highlighted,        value.is_last_page,
      views.add(value.candies), views.add(value.comments),
      views.add(value.labels)};
  return weasel_archive_encode_candidates(&input, &result, copy_output);
}

bool weasel::test::encode_style(const ui_style& style, std::wstring& result) {
  return encode_style_snapshot(style_data::capture_style(style), result);
}

bool weasel::test::encode_style_snapshot(const style_data::Style& style,
                                         std::wstring& result) {
  return weasel_archive_encode_style(&style, &result, copy_output) != 0;
}
