#pragma once

#include <WeaselIPCData.h>
#include <WeaselStyleRust.h>
#include <WeaselSystemTheme.h>
#include <array>
#include <string>

namespace weasel {

enum ColorFormat { COLOR_ABGR = 0, COLOR_ARGB, COLOR_RGBA };

inline bool ParseColorValue(const std::string& text,
                            ColorFormat fmt,
                            unsigned int* out) {
  return weasel_style_parse_color(
             reinterpret_cast<const std::uint8_t*>(text.data()), text.size(),
             fmt, out) != 0;
}

inline bool ResolveThemeColor(const std::string& text,
                              ColorFormat format,
                              unsigned int* out,
                              std::optional<system_theme::Palette>& palette) {
  if (!out)
    return false;
  if (!system_theme::IsReference(text))
    return ParseColorValue(text, format, out);
  // Use one consistent palette for the whole style, including fallback colors.
  if (!palette)
    palette = system_theme::Snapshot();
  return system_theme::Resolve(*palette, text, out);
}

// The canonical list of user-editable color keys, in display order.
inline const std::array<const char*, 22>& GetColorKeys() {
  static const std::array<const char*, 22> keys = {
      "back_color",
      "shadow_color",
      "prevpage_color",
      "nextpage_color",
      "text_color",
      "candidate_text_color",
      "candidate_back_color",
      "border_color",
      "hilited_text_color",
      "hilited_back_color",
      "hilited_candidate_text_color",
      "hilited_candidate_back_color",
      "hilited_candidate_shadow_color",
      "hilited_shadow_color",
      "candidate_shadow_color",
      "candidate_border_color",
      "hilited_candidate_border_color",
      "label_color",
      "hilited_label_color",
      "comment_text_color",
      "hilited_comment_text_color",
      "hilited_mark_color"};
  return keys;
}

// Maps a color key to the corresponding UIStyle field, or nullptr when the key
// is unknown. This is the single source of truth for key-to-field resolution.
inline const int* GetStyleColorField(const UIStyle& style,
                                     const std::string& key) {
  if (key == "back_color")
    return &style.back_color;
  if (key == "shadow_color")
    return &style.shadow_color;
  if (key == "prevpage_color")
    return &style.prevpage_color;
  if (key == "nextpage_color")
    return &style.nextpage_color;
  if (key == "text_color")
    return &style.text_color;
  if (key == "candidate_text_color")
    return &style.candidate_text_color;
  if (key == "candidate_back_color")
    return &style.candidate_back_color;
  if (key == "border_color")
    return &style.border_color;
  if (key == "hilited_text_color")
    return &style.hilited_text_color;
  if (key == "hilited_back_color")
    return &style.hilited_back_color;
  if (key == "hilited_candidate_text_color")
    return &style.hilited_candidate_text_color;
  if (key == "hilited_candidate_back_color")
    return &style.hilited_candidate_back_color;
  if (key == "hilited_candidate_shadow_color")
    return &style.hilited_candidate_shadow_color;
  if (key == "hilited_shadow_color")
    return &style.hilited_shadow_color;
  if (key == "candidate_shadow_color")
    return &style.candidate_shadow_color;
  if (key == "candidate_border_color")
    return &style.candidate_border_color;
  if (key == "hilited_candidate_border_color")
    return &style.hilited_candidate_border_color;
  if (key == "label_color")
    return &style.label_text_color;
  if (key == "hilited_label_color")
    return &style.hilited_label_text_color;
  if (key == "comment_text_color")
    return &style.comment_text_color;
  if (key == "hilited_comment_text_color")
    return &style.hilited_comment_text_color;
  if (key == "hilited_mark_color")
    return &style.hilited_mark_color;
  return nullptr;
}

inline int* GetStyleColorField(UIStyle& style, const std::string& key) {
  return const_cast<int*>(
      GetStyleColorField(static_cast<const UIStyle&>(style), key));
}

}  // namespace weasel
