#include <rust/cxx.h>
#include "archive_rust_adapter.h"
#include <weasel_layout_bridge.h>
#include <weasel_style_bridge.h>

import weasel.style.snapshot;

namespace {
using namespace weasel;

std::vector<std::uint16_t> raw_units(std::wstring_view input) {
  return {input.begin(), input.end()};
}

std::vector<ipc_text> native_texts(
    const rust::Vec<layout_data::FrameText>& group) {
  std::vector<ipc_text> result;
  result.reserve(group.size());
  for (const auto& item : group) {
    ipc_text text(style_data::wide_text(item.text));
    text.attributes.reserve(item.attributes.size());
    for (const auto& value : item.attributes) {
      // The Rust decoder has validated the closed legacy attribute enum.
      text_attribute attr(value.range.start, value.range.end,
                          static_cast<text_attribute_type>(value.kind));
      attr.range.cursor = value.range.cursor;
      text.attributes.push_back(attr);
    }
    result.push_back(std::move(text));
  }
  return result;
}
}  // namespace

bool weasel::test::archive_rust_adapter::DecodeCandidates(
    std::wstring_view input,
    candidate_info& result) {
  try {
    const auto units = raw_units(input);
    auto decoded = layout_data::decode_candidate_archive(
        rust::Slice<const std::uint16_t>(units.data(), units.size()));
    candidate_info value;
    value.current_page = decoded.current_page;
    value.total_pages = decoded.total_pages;
    value.highlighted = decoded.highlighted;
    value.is_last_page = decoded.last_page;
    value.candies = native_texts(decoded.candidates);
    value.comments = native_texts(decoded.comments);
    value.labels = native_texts(decoded.labels);
    result = std::move(value);
    return true;
  } catch (const rust::Error&) {
    return false;
  }
}

bool weasel::test::archive_rust_adapter::DecodeStyle(std::wstring_view input,
                                                     ui_style& result) {
  try {
    const auto units = raw_units(input);
    auto decoded = style_data::decode_style_archive(
        rust::Slice<const std::uint16_t>(units.data(), units.size()));
    auto value = style_data::render_style(decoded);
    // Extensions are separate protocol fields, not part of the archive.
    value.reserve_mark_space = result.reserve_mark_space;
    value.independent_render_mode = result.independent_render_mode;
    result = std::move(value);
    return true;
  } catch (const rust::Error&) {
    return false;
  }
}
