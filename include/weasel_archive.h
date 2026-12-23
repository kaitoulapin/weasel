#pragma once
#include <WeaselIPCData.h>
#include <string>
#include <string_view>

namespace weasel::archive {
// Encodes the legacy IPC archive format. No native Boost writer is involved.
bool EncodeCandidates(const CandidateInfo&, std::wstring&);
bool EncodeStyle(const UIStyle&, std::wstring&);
// Decode only the two fixed wire schemas, without modifying the destination
// when the payload is malformed. No Rust or Boost dependency on the client.
bool DecodeCandidates(std::wstring_view, CandidateInfo&);
bool DecodeStyle(std::wstring_view, UIStyle&);
}  // namespace weasel::archive
