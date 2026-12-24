#pragma once
#include <WeaselIPCData.h>
#include <WeaselStyleRust.h>
#include <weasel_style_bridge.h>

namespace weasel::style_data {
// Native UIStyle is a rendering/TSF projection, never the wire schema owner.
Style capture_style(const UIStyle&);
UIStyle render_style(const Style&);
bool resolve_snapshot(const StyleConfigReader&,
                      Style&,
                      bool initialize,
                      std::string_view theme,
                      bool colors_only);
std::wstring wide_text(const rust::Vec<uint16_t>&);
rust::Vec<uint16_t> utf16_text(std::wstring_view);
}  // namespace weasel::style_data
