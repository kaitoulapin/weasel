module;
#include <ipc/model.h>
#include <string_view>

#include <cstdint>
#include <limits>
#include <type_traits>
#include <utility>

module weasel.tsf.archive;

namespace {
using namespace weasel;

// This is a reader for the existing wide-text IPC schema, not a general
// serialization library. Strings are counted in UTF-16 code units.
class Reader {
 public:
  explicit Reader(std::wstring_view input) : input_(input) {}

  bool Header() {
    std::wstring_view signature;
    int version;
    // The fixed object/vector metadata is unchanged in archive versions
    // 18 through 20. Unknown future layouts must not be guessed.
    return read_text(signature) && signature == L"serialization::archive" &&
           Read(version) && version >= 18 && version <= 20 && Metadata();
  }

  bool Metadata() { return Zero() && Zero(); }

  bool Read(int& value) {
    uint64_t magnitude;
    SkipSpace();
    const bool negative = !input_.empty() && input_.front() == L'-';
    if (negative)
      input_.remove_prefix(1);
    constexpr auto max = static_cast<uint64_t>(std::numeric_limits<int>::max());
    if (!Unsigned(magnitude, max + negative))
      return false;
    value = static_cast<int>(negative ? -static_cast<int64_t>(magnitude)
                                      : static_cast<int64_t>(magnitude));
    return true;
  }

  bool Read(bool& value) {
    int number;
    if (!Read(number) || (number != 0 && number != 1))
      return false;
    value = number != 0;
    return true;
  }

  bool Read(std::wstring& value) {
    std::wstring_view text;
    if (!read_text(text))
      return false;
    value.assign(text);
    return true;
  }

  template <typename E>
    requires std::is_enum_v<E>
  bool Read(E& value) {
    int number;
    if (!Read(number))
      return false;
    // The legacy archive stores enum values as signed integers. In
    // particular FORCE_DWORD is serialized as -1, not 4294967295.
    if constexpr (std::is_same_v<E, ui_style::anti_alias_mode>) {
      if (number == -1) {
        value = ui_style::anti_alias_mode::force_dword;
        return true;
      }
      if (number < 0 ||
          number > static_cast<int>(ui_style::anti_alias_mode::aliased))
        return false;
    } else {
      constexpr int max = [] {
        if constexpr (std::is_same_v<E, text_attribute_type>)
          return int(text_attribute_type::last_type);
        else if constexpr (std::is_same_v<E, ui_style::preedit_mode>)
          return int(ui_style::preedit_mode::preview_all);
        else if constexpr (std::is_same_v<E, ui_style::hover_mode>)
          return int(ui_style::hover_mode::hilite);
        else if constexpr (std::is_same_v<E, ui_style::layout_kind>)
          return int(ui_style::layout_kind::layout_type_last);
        else {
          static_assert(std::is_same_v<E, ui_style::layout_alignment>);
          return int(ui_style::layout_alignment::align_top);
        }
      }();
      if (number < 0 || number > max)
        return false;
    }
    value = static_cast<E>(number);
    return true;
  }

  bool Count(size_t& count) {
    uint64_t number;
    SkipSpace();
    if (!Unsigned(number, input_.size()) || !Zero())
      return false;
    // Even an empty ipc_text or a minimal text_attribute needs at least four
    // code units. Reject impossible counts before allocating a vector.
    if (number > input_.size() / 4)
      return false;
    count = static_cast<size_t>(number);
    return true;
  }

  bool Done() {
    SkipSpace();
    return input_.empty();
  }

 private:
  static bool Space(wchar_t c) {
    return c == L' ' || (c >= L'\t' && c <= L'\r');
  }

  void SkipSpace() {
    while (!input_.empty() && Space(input_.front()))
      input_.remove_prefix(1);
  }

  bool Unsigned(uint64_t& value, uint64_t limit) {
    value = 0;
    size_t length = 0;
    for (const auto c : input_) {
      if (c < L'0' || c > L'9')
        break;
      const auto digit = static_cast<uint64_t>(c - L'0');
      if (digit > limit || value > (limit - digit) / 10)
        return false;
      value = value * 10 + digit;
      ++length;
    }
    if (length == 0 || (length < input_.size() && !Space(input_[length])))
      return false;
    input_.remove_prefix(length);
    return true;
  }

  bool Zero() {
    int value;
    return Read(value) && value == 0;
  }

  bool read_text(std::wstring_view& text) {
    uint64_t length;
    SkipSpace();
    if (!Unsigned(length, input_.size()) || input_.empty())
      return false;
    // Exactly one separator precedes the string. Additional spaces, tabs
    // and embedded NULs are part of the value and must be preserved.
    input_.remove_prefix(1);
    if (length > input_.size())
      return false;
    text = input_.substr(0, static_cast<size_t>(length));
    input_.remove_prefix(static_cast<size_t>(length));
    return true;
  }

  std::wstring_view input_;
};

// Boost registers each class only on its first occurrence, even when a
// vector is empty. Each archive has its own registration state.
class CandidateReader {
 public:
  explicit CandidateReader(Reader& reader) : reader_(reader) {}

  bool Read(std::vector<ipc_text>& group) {
    size_t count;
    if (!Register(texts_) || !reader_.Count(count))
      return false;
    group.resize(count);
    for (auto& text : group) {
      if (!Register(text_) || !reader_.Read(text.str) ||
          !ReadAttributes(text.attributes))
        return false;
    }
    return true;
  }

 private:
  bool Register(bool& registered) {
    if (registered)
      return true;
    registered = true;
    return reader_.Metadata();
  }

  bool ReadAttributes(std::vector<text_attribute>& attributes) {
    size_t count;
    if (!Register(attributes_) || !reader_.Count(count))
      return false;
    attributes.resize(count);
    for (auto& attr : attributes) {
      if (!Register(attribute_) || !Register(range_) ||
          !reader_.Read(attr.range.start) || !reader_.Read(attr.range.end) ||
          !reader_.Read(attr.range.cursor) || !reader_.Read(attr.type))
        return false;
    }
    return true;
  }

  Reader& reader_;
  bool texts_ = false;
  bool text_ = false;
  bool attributes_ = false;
  bool attribute_ = false;
  bool range_ = false;
};
}  // namespace

bool weasel::archive::DecodeCandidates(std::wstring_view input,
                                       candidate_info& result) {
  Reader reader(input);
  CandidateReader candidates(reader);
  candidate_info value;
  if (!reader.Header() || !reader.Read(value.current_page) ||
      !reader.Read(value.total_pages) || !reader.Read(value.highlighted) ||
      !reader.Read(value.is_last_page) || !candidates.Read(value.candies) ||
      !candidates.Read(value.comments) || !candidates.Read(value.labels) ||
      !reader.Done())
    return false;
  result = std::move(value);
  return true;
}

bool weasel::archive::DecodeStyle(std::wstring_view input, ui_style& result) {
  Reader reader(input);
  if (!reader.Header())
    return false;
  ui_style value;
#define ARCHIVE_FIELD(name)     \
  if (!reader.Read(value.name)) \
    return false;
#include "../../weasel-rs/weasel-core/archive-fields.inc"
#undef ARCHIVE_FIELD
  if (!reader.Done())
    return false;
  // This extension is transmitted separately in the config response.
  value.reserve_mark_space = result.reserve_mark_space;
  value.independent_render_mode = result.independent_render_mode;
  result = std::move(value);
  return true;
}
