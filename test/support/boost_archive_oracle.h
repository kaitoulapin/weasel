#pragma once

// Test-only reference implementation of the historical wire format.
#include <ipc/model.h>
#include <boost/serialization/vector.hpp>
#include <boost/serialization/string.hpp>

namespace boost {
namespace serialization {
template <typename Archive>
void serialize(Archive& ar, weasel::ui_style& s, const unsigned int version) {
#define ARCHIVE_FIELD(name) ar & s.name;
#include "../../weasel-rs/weasel-core/archive-fields.inc"
#undef ARCHIVE_FIELD
}

template <typename Archive>
void serialize(Archive& ar,
               weasel::candidate_info& s,
               const unsigned int version) {
  ar & s.current_page;
  ar & s.total_pages;
  ar & s.highlighted;
  ar & s.is_last_page;
  ar & s.candies;
  ar & s.comments;
  ar & s.labels;
}
template <typename Archive>
void serialize(Archive& ar, weasel::ipc_text& s, const unsigned int version) {
  ar & s.str;
  ar & s.attributes;
}
template <typename Archive>
void serialize(Archive& ar,
               weasel::text_attribute& s,
               const unsigned int version) {
  ar & s.range;
  ar & s.type;
}
template <typename Archive>
void serialize(Archive& ar, weasel::text_range& s, const unsigned int version) {
  ar & s.start;
  ar & s.end;
  ar & s.cursor;
}
}  // namespace serialization
}  // namespace boost
