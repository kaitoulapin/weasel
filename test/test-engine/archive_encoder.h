#pragma once
#include <WeaselIPCData.h>
#include <string>
#include <weasel_style_bridge.h>

namespace weasel::test {
// Invoke the real Rust writers for byte-level comparison against Boost.
bool encode_candidates(const candidate_info&, std::wstring&);
bool encode_style(const ui_style&, std::wstring&);
bool encode_style_snapshot(const style_data::Style&, std::wstring&);
}  // namespace weasel::test
