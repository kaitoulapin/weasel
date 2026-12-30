#pragma once
#include <WeaselIPCData.h>
#include <string_view>

namespace weasel::test::archive_rust_adapter {
bool DecodeCandidates(std::wstring_view input, CandidateInfo& result);
bool DecodeStyle(std::wstring_view input, UIStyle& result);
}  // namespace weasel::test::archive_rust_adapter
