#pragma once
#include <WeaselIPCData.h>
#include <string_view>

namespace weasel::test::archive_rust_adapter {
bool DecodeCandidates(std::wstring_view input, candidate_info& result);
bool DecodeStyle(std::wstring_view input, ui_style& result);
}  // namespace weasel::test::archive_rust_adapter
