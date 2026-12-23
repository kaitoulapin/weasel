#pragma once

// Test-only reference implementation of the historical wire format.
#include <WeaselIPCData.h>
#include <boost/serialization/vector.hpp>
#include <boost/serialization/string.hpp>

namespace boost {
namespace serialization {
template <typename Archive>
void serialize(Archive& ar, weasel::UIStyle& s, const unsigned int version) {
#define ARCHIVE_FIELD(name) ar & s.name;
#include <weasel_style_archive_fields.inc>
#undef ARCHIVE_FIELD
}

template <typename Archive>
void serialize(Archive& ar,
               weasel::CandidateInfo& s,
               const unsigned int version) {
  ar & s.currentPage;
  ar & s.totalPages;
  ar & s.highlighted;
  ar & s.is_last_page;
  ar & s.candies;
  ar & s.comments;
  ar & s.labels;
}
template <typename Archive>
void serialize(Archive& ar, weasel::Text& s, const unsigned int version) {
  ar & s.str;
  ar & s.attributes;
}
template <typename Archive>
void serialize(Archive& ar,
               weasel::TextAttribute& s,
               const unsigned int version) {
  ar & s.range;
  ar & s.type;
}
template <typename Archive>
void serialize(Archive& ar, weasel::TextRange& s, const unsigned int version) {
  ar & s.start;
  ar & s.end;
  ar & s.cursor;
}
}  // namespace serialization
}  // namespace boost
