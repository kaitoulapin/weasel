#include <weasel_archive.h>
#include <array>
#include <cstdint>
#include <vector>

namespace {
struct Wide {
  const wchar_t* data;
  size_t len;
};
struct Attribute {
  int32_t start, end, cursor, kind;
};
struct TextView {
  Wide text;
  const Attribute* attributes;
  size_t attribute_count;
};
struct Group {
  const TextView* data;
  size_t len;
};
struct CandidatesView {
  int32_t current_page, total_pages, highlighted, is_last_page;
  Group candies, comments, labels;
};
using Output = int (*)(void*, const wchar_t*, size_t);
extern "C" int weasel_archive_encode_candidates(const CandidatesView*,
                                                void*,
                                                Output);
static_assert(sizeof(wchar_t) == sizeof(uint16_t));
static_assert(sizeof(int) == sizeof(int32_t));

Wide View(const std::wstring& value) {
  return {value.data(), value.size()};
}

int CopyOutput(void* context, const wchar_t* text, size_t len) noexcept {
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
struct CandidateViews {
  std::vector<TextView> text;
  std::vector<Attribute> attributes;

  explicit CandidateViews(const weasel::CandidateInfo& value) {
    size_t count = 0, attr_count = 0;
    for (const auto* group : {&value.candies, &value.comments, &value.labels}) {
      count += group->size();
      for (const auto& item : *group)
        attr_count += item.attributes.size();
    }
    text.reserve(count);
    attributes.reserve(attr_count);
  }
  Group Add(const std::vector<weasel::Text>& items) {
    const auto start = text.size();
    for (const auto& item : items) {
      const auto attr_start = attributes.size();
      for (const auto& attr : item.attributes) {
        attributes.push_back({attr.range.start, attr.range.end,
                              attr.range.cursor,
                              static_cast<int32_t>(attr.type)});
      }
      text.push_back(
          {View(item.str),
           item.attributes.empty() ? nullptr : attributes.data() + attr_start,
           item.attributes.size()});
    }
    return {items.empty() ? nullptr : text.data() + start, items.size()};
  }
};
}  // namespace

bool weasel::archive::EncodeCandidates(const CandidateInfo& value,
                                       std::wstring& result) {
  CandidateViews views(value);
  const CandidatesView input{
      value.currentPage,        value.totalPages,
      value.highlighted,        value.is_last_page,
      views.Add(value.candies), views.Add(value.comments),
      views.Add(value.labels)};
  return weasel_archive_encode_candidates(&input, &result, CopyOutput);
}
