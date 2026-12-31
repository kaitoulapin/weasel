module weasel.tsf.response_parser;

import std;
import weasel.tsf.archive;

using namespace weasel;

void response_parser::store_style(const std::wstring& value) {
  if (style_ && !archive::decode_style(value, *style_))
    archive_valid_ = false;
}
