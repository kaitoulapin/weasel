#pragma once
#include <WeaselIPCData.h>
#include <string>
#include <string_view>

namespace weasel::archive {
// Decode only the two fixed wire schemas, without modifying the destination
// when the payload is malformed. No Rust or Boost dependency on the client.
bool DecodeCandidates(std::wstring_view, candidate_info&);
bool DecodeStyle(std::wstring_view, ui_style&);
}  // namespace weasel::archive
