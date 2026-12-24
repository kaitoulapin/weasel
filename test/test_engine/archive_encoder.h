#pragma once
#include <WeaselIPCData.h>
#include <string>

namespace weasel::test {
// Invoke the real Rust writers for byte-level comparison against Boost.
bool encode_candidates(const CandidateInfo&, std::wstring&);
bool encode_style(const UIStyle&, std::wstring&);
}  // namespace weasel::test
