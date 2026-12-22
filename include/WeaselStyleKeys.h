#pragma once

#include <cstddef>
#include <iterator>
#include <vector>

namespace weasel {

// Canonical enum values and legacy keys used by the native theme preview.
// Presentation labels and field types live in Rust's settings model and FTL.
struct StyleChoice {
  const char* value;
};

struct StyleKeyInfo {
  const char* key;
  const StyleChoice* choices;
  std::size_t choice_count;
};

inline const std::vector<StyleKeyInfo>& GetStyleKeys() {
  static const StyleChoice kLayoutTypeChoices[] = {
      {"vertical"},
      {"horizontal"},
      {"vertical_text"},
      {"vertical+fullscreen"},
      {"horizontal+fullscreen"},
      {"vertical_text+fullscreen"},
  };
  static const StyleChoice kAlignTypeChoices[] = {
      {"top"},
      {"center"},
      {"bottom"},
  };
  static const StyleChoice kPreeditTypeChoices[] = {
      {"composition"},
      {"preview"},
      {"preview_all"},
  };
  static const StyleChoice kAntialiasChoices[] = {
      {"default"}, {"cleartype"}, {"grayscale"}, {"aliased"}, {"force_dword"},
  };
  static const StyleChoice kHoverTypeChoices[] = {
      {"none"},
      {"semi_hilite"},
      {"hilite"},
  };

  static const std::vector<StyleKeyInfo> kKeys = {
      {"style/color_scheme", nullptr, 0},
      {"style/color_scheme_dark", nullptr, 0},
      {"style/layout/type", kLayoutTypeChoices, std::size(kLayoutTypeChoices)},
      {"style/layout/align_type", kAlignTypeChoices,
       std::size(kAlignTypeChoices)},
      {"style/preedit_type", kPreeditTypeChoices,
       std::size(kPreeditTypeChoices)},
      {"style/antialias_mode", kAntialiasChoices, std::size(kAntialiasChoices)},
      {"style/hover_type", kHoverTypeChoices, std::size(kHoverTypeChoices)},
      {"style/inline_preedit", nullptr, 0},
      {"style/display_tray_icon", nullptr, 0},
      {"style/ascii_tip_follow_cursor", nullptr, 0},
      {"style/paging_on_scroll", nullptr, 0},
      {"style/click_to_capture", nullptr, 0},
      {"style/enhanced_position", nullptr, 0},
      {"style/vertical_auto_reverse", nullptr, 0},
      {"style/vertical_text_left_to_right", nullptr, 0},
      {"style/vertical_text_with_wrap", nullptr, 0},
      {"style/vertical_right_to_left", nullptr, 0},
      {"style/candidate_abbreviate_length", nullptr, 0},
      {"style/label_format", nullptr, 0},
      {"style/mark_text", nullptr, 0},
      {"style/layout/border", nullptr, 0},
      {"style/layout/margin_x", nullptr, 0},
      {"style/layout/margin_y", nullptr, 0},
      {"style/layout/spacing", nullptr, 0},
      {"style/layout/candidate_spacing", nullptr, 0},
      {"style/layout/reserve_mark_space", nullptr, 0},
      {"style/layout/hilite_spacing", nullptr, 0},
      {"style/layout/hilite_padding_x", nullptr, 0},
      {"style/layout/hilite_padding_y", nullptr, 0},
      {"style/layout/hilited_corner_radius", nullptr, 0},
      {"style/layout/corner_radius", nullptr, 0},
      {"style/layout/shadow_radius", nullptr, 0},
      {"style/layout/shadow_offset_x", nullptr, 0},
      {"style/layout/shadow_offset_y", nullptr, 0},
      {"style/layout/min_width", nullptr, 0},
      {"style/layout/max_width", nullptr, 0},
      {"style/layout/min_height", nullptr, 0},
      {"style/layout/max_height", nullptr, 0},
      {"style/layout/baseline", nullptr, 0},
      {"style/layout/linespacing", nullptr, 0},
  };
  return kKeys;
}

}  // namespace weasel
