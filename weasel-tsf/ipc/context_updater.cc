module;
#include <ipc/model.h>
#include <cstdlib>

module weasel.tsf.response_parser;

import std;
import weasel.tsf.archive;
import weasel.text;

using namespace weasel;

void response_parser::store_context(const key_parts& k,
                                    std::wstring const& value) {
  if (!context_ || k.size() < 2)
    return;

  if (k.at(1) == L"preedit") {
    store_text(context_->preedit, k, value);
    return;
  }

  if (k.at(1) == L"aux") {
    store_text(context_->aux, k, value);
    return;
  }

  if (k.at(1) == L"cand") {
    store_candidates(value);
    return;
  }
}

void response_parser::store_text(ipc_text& target,
                                 const key_parts& k,
                                 std::wstring const& value) {
  if (k.size() == 2) {
    target.clear();
    target.str = unescape_string(value);
    return;
  }
  if (k.size() == 3) {
    // ctx.preedit.cursor
    if (k.at(2) == L"cursor") {
      std::vector<std::wstring> vec;
      split(vec, value, L",");
      if (vec.size() < 2)
        return;

      weasel::text_attribute attr;
      attr.type = text_attribute_type::highlighted;
      attr.range.start = _wtoi(vec.front().c_str());
      attr.range.end = _wtoi(vec.at(1).c_str());
      if (vec.size() > 2)
        attr.range.cursor = _wtoi(vec.at(2).c_str());

      target.attributes.push_back(attr);
      return;
    }
  }
}

void response_parser::store_candidates(std::wstring const& value) {
  candidate_info& cinfo = context_->cinfo;
  if (!archive::decode_candidates(value, cinfo)) {
    archive_valid_ = false;
    return;
  }

  for (auto& cand : cinfo.candies)
    cand.str = unescape_string(cand.str);
  for (auto& label : cinfo.labels)
    label.str = unescape_string(label.str);
  for (auto& comment : cinfo.comments)
    comment.str = unescape_string(comment.str);
}

void response_parser::store_status(const key_parts& k,
                                   std::wstring const& value) {
  if (!status_ || k.size() < 2)
    return;

  const bool bool_value = (!value.empty() && value != L"0");

  if (k.at(1) == L"schema_id") {
    status_->schema_id = value;
    return;
  }

  if (k.at(1) == L"ascii_mode") {
    status_->ascii_mode = bool_value;
    return;
  }

  if (k.at(1) == L"composing") {
    status_->composing = bool_value;
    return;
  }

  if (k.at(1) == L"disabled") {
    status_->disabled = bool_value;
    return;
  }

  if (k.at(1) == L"full_shape") {
    status_->full_shape = bool_value;
    return;
  }
}
