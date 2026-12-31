#pragma once

#include <array>
#include <span>
#include <string_view>
#include <vector>

namespace weasel {

// Canonical enum values and legacy keys used by the native theme preview.
// Presentation labels and field types live in Rust's settings model and FTL.
struct style_key_info {
  const char* key;
  std::span<const std::string_view> choices;
};

inline const std::vector<style_key_info>& get_style_keys() {
  static constexpr std::array<std::string_view, 6> layout_type_choices{
      "vertical",
      "horizontal",
      "vertical_text",
      "vertical+fullscreen",
      "horizontal+fullscreen",
      "vertical_text+fullscreen"};
  static constexpr std::array<std::string_view, 3> align_type_choices{
      "top", "center", "bottom"};
  static constexpr std::array<std::string_view, 3> preedit_type_choices{
      "composition", "preview", "preview_all"};
  static constexpr std::array<std::string_view, 5> antialias_choices{
      "default", "cleartype", "grayscale", "aliased", "force_dword"};
  static constexpr std::array<std::string_view, 3> hover_type_choices{
      "none", "semi_hilite", "hilite"};

  static const std::vector<style_key_info> keys = {
      {"style/color_scheme", {}},
      {"style/color_scheme_dark", {}},
      {"style/layout/type", layout_type_choices},
      {"style/layout/align_type", align_type_choices},
      {"style/preedit_type", preedit_type_choices},
      {"style/antialias_mode", antialias_choices},
      {"style/hover_type", hover_type_choices},
      {"style/inline_preedit", {}},
      {"style/display_tray_icon", {}},
      {"style/ascii_tip_follow_cursor", {}},
      {"style/paging_on_scroll", {}},
      {"style/click_to_capture", {}},
      {"style/enhanced_position", {}},
      {"style/vertical_auto_reverse", {}},
      {"style/vertical_text_left_to_right", {}},
      {"style/vertical_text_with_wrap", {}},
      {"style/vertical_right_to_left", {}},
      {"style/candidate_abbreviate_length", {}},
      {"style/label_format", {}},
      {"style/mark_text", {}},
      {"style/layout/border", {}},
      {"style/layout/margin_x", {}},
      {"style/layout/margin_y", {}},
      {"style/layout/spacing", {}},
      {"style/layout/candidate_spacing", {}},
      {"style/layout/reserve_mark_space", {}},
      {"style/layout/hilite_spacing", {}},
      {"style/layout/hilite_padding_x", {}},
      {"style/layout/hilite_padding_y", {}},
      {"style/layout/hilited_corner_radius", {}},
      {"style/layout/corner_radius", {}},
      {"style/layout/shadow_radius", {}},
      {"style/layout/shadow_offset_x", {}},
      {"style/layout/shadow_offset_y", {}},
      {"style/layout/min_width", {}},
      {"style/layout/max_width", {}},
      {"style/layout/min_height", {}},
      {"style/layout/max_height", {}},
      {"style/layout/baseline", {}},
      {"style/layout/linespacing", {}},
  };
  return keys;
}

}  // namespace weasel
