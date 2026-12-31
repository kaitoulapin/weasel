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
class archive_reader {
 public:
  explicit archive_reader(std::wstring_view input) : input_(input) {}

  bool read_header() {
    std::wstring_view signature;
    int version{};
    // The fixed object/vector metadata is unchanged in archive versions
    // 18 through 20. Unknown future layouts must not be guessed.
    return read_text(signature) && signature == L"serialization::archive" &&
           read(version) && version >= oldest_archive_version &&
           version <= newest_archive_version && read_metadata();
  }

  bool read_metadata() { return read_zero() && read_zero(); }

  bool read(int& value) {
    uint64_t magnitude{};
    skip_space();
    const bool negative = !input_.empty() && input_.front() == L'-';
    if (negative)
      input_.remove_prefix(1);
    constexpr auto max = static_cast<uint64_t>(std::numeric_limits<int>::max());
    if (!read_unsigned(magnitude, max + negative))
      return false;
    value = static_cast<int>(negative ? -static_cast<int64_t>(magnitude)
                                      : static_cast<int64_t>(magnitude));
    return true;
  }

  bool read(bool& value) {
    int number{};
    if (!read(number) || (number != 0 && number != 1))
      return false;
    value = number != 0;
    return true;
  }

  bool read(std::wstring& value) {
    std::wstring_view text;
    if (!read_text(text))
      return false;
    value.assign(text);
    return true;
  }

  template <typename E>
    requires std::is_enum_v<E>
  bool read(E& value) {
    int number{};
    if (!read(number))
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
          return static_cast<int>(text_attribute_type::last_type);
        else if constexpr (std::is_same_v<E, ui_style::preedit_mode>)
          return static_cast<int>(ui_style::preedit_mode::preview_all);
        else if constexpr (std::is_same_v<E, ui_style::hover_mode>)
          return static_cast<int>(ui_style::hover_mode::hilite);
        else if constexpr (std::is_same_v<E, ui_style::layout_kind>)
          return static_cast<int>(ui_style::layout_kind::layout_type_last);
        else {
          static_assert(std::is_same_v<E, ui_style::layout_alignment>);
          return static_cast<int>(ui_style::layout_alignment::align_top);
        }
      }();
      if (number < 0 || number > max)
        return false;
    }
    value = static_cast<E>(number);
    return true;
  }

  bool read_count(size_t& count) {
    uint64_t number{};
    skip_space();
    if (!read_unsigned(number, input_.size()) || !read_zero())
      return false;
    // Even an empty ipc_text or a minimal text_attribute needs at least four
    // code units. Reject impossible counts before allocating a vector.
    if (number > input_.size() / minimum_item_units)
      return false;
    count = static_cast<size_t>(number);
    return true;
  }

  bool done() {
    skip_space();
    return input_.empty();
  }

 private:
  static constexpr int oldest_archive_version = 18;
  static constexpr int newest_archive_version = 20;
  static constexpr std::size_t minimum_item_units = 4;
  static constexpr std::uint64_t decimal_radix = 10;

  static bool is_space(wchar_t c) {
    return c == L' ' || (c >= L'\t' && c <= L'\r');
  }

  void skip_space() {
    while (!input_.empty() && is_space(input_.front()))
      input_.remove_prefix(1);
  }

  bool read_unsigned(uint64_t& value, uint64_t limit) {
    value = 0;
    size_t length = 0;
    for (const auto c : input_) {
      if (c < L'0' || c > L'9')
        break;
      const auto digit = static_cast<uint64_t>(c - L'0');
      if (digit > limit || value > (limit - digit) / decimal_radix)
        return false;
      value = value * decimal_radix + digit;
      ++length;
    }
    // Guarded index; the size check proves the lookup is valid.
    // NOLINTNEXTLINE(cppcoreguidelines-pro-bounds-avoid-unchecked-container-access)
    if (length == 0 || (length < input_.size() && !is_space(input_[length])))
      return false;
    input_.remove_prefix(length);
    return true;
  }

  bool read_zero() {
    int value{};
    return read(value) && value == 0;
  }

  bool read_text(std::wstring_view& text) {
    uint64_t length{};
    skip_space();
    if (!read_unsigned(length, input_.size()) || input_.empty())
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
class candidate_reader {
 public:
  explicit candidate_reader(archive_reader& reader) : reader_(reader) {}
  // Registration flags belong to exactly one archive cursor. Copying or
  // moving this reader could duplicate or detach the registration state.
  candidate_reader(const candidate_reader&) = delete;
  candidate_reader& operator=(const candidate_reader&) = delete;
  candidate_reader(candidate_reader&&) = delete;
  candidate_reader& operator=(candidate_reader&&) = delete;
  ~candidate_reader() = default;

  bool read(std::vector<ipc_text>& group) {
    size_t count{};
    if (!register_class(texts_) || !reader_.read_count(count))
      return false;
    group.resize(count);
    for (auto& text : group) {
      if (!register_class(text_) || !reader_.read(text.str) ||
          !read_attributes(text.attributes))
        return false;
    }
    return true;
  }

 private:
  bool register_class(bool& registered) {
    if (registered)
      return true;
    registered = true;
    return reader_.read_metadata();
  }

  bool read_attributes(std::vector<text_attribute>& attributes) {
    size_t count{};
    if (!register_class(attributes_) || !reader_.read_count(count))
      return false;
    attributes.resize(count);
    for (auto& attr : attributes) {
      if (!register_class(attribute_) || !register_class(range_) ||
          !reader_.read(attr.range.start) || !reader_.read(attr.range.end) ||
          !reader_.read(attr.range.cursor) || !reader_.read(attr.type))
        return false;
    }
    return true;
  }

  archive_reader& reader_;
  bool texts_ = false;
  bool text_ = false;
  bool attributes_ = false;
  bool attribute_ = false;
  bool range_ = false;
};
}  // namespace

bool weasel::archive::decode_candidates(std::wstring_view input,
                                        candidate_info& result) {
  archive_reader reader(input);
  candidate_reader candidates(reader);
  candidate_info value;
  if (!reader.read_header() || !reader.read(value.current_page) ||
      !reader.read(value.total_pages) || !reader.read(value.highlighted) ||
      !reader.read(value.is_last_page) || !candidates.read(value.candies) ||
      !candidates.read(value.comments) || !candidates.read(value.labels) ||
      !reader.done())
    return false;
  result = std::move(value);
  return true;
}

bool weasel::archive::decode_style(std::wstring_view input, ui_style& result) {
  archive_reader reader(input);
  if (!reader.read_header())
    return false;
  ui_style value;
// The ordered schema is shared with Rust's build.rs, which consumes the
// same literal field list. This local X-macro intentionally expands it.
// NOLINTNEXTLINE(cppcoreguidelines-macro-usage)
#define ARCHIVE_FIELD(name)     \
  if (!reader.read(value.name)) \
    return false;
#include "../../weasel-rs/weasel-core/archive-fields.inc"
#undef ARCHIVE_FIELD
  if (!reader.done())
    return false;
  // This extension is transmitted separately in the config response.
  value.reserve_mark_space = result.reserve_mark_space;
  value.independent_render_mode = result.independent_render_mode;
  result = std::move(value);
  return true;
}
