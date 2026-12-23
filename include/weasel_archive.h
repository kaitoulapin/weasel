#pragma once
#include <WeaselIPCData.h>
#include <string>

namespace weasel::archive {
// Encodes the legacy IPC archive format. No native Boost writer is involved.
bool EncodeCandidates(const CandidateInfo&, std::wstring&);
bool EncodeStyle(const UIStyle&, std::wstring&);
}  // namespace weasel::archive
