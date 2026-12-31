#pragma once

#include <cstdint>
#include <string>
#include <vector>

namespace weasel {

enum class text_attribute_type : int {
  none = 0,
  highlighted = 1,
  last_type = 2
};

struct text_range {
  text_range() = default;
  text_range(int start, int end, int cursor)
      : start(start), end(end), cursor(cursor) {}
  bool operator==(const text_range&) const = default;
  int start = 0;
  int end = 0;
  int cursor = -1;
};

struct text_attribute {
  text_attribute() = default;
  text_attribute(int start, int end, text_attribute_type type)
      : range(start, end, -1), type(type) {}
  bool operator==(const text_attribute&) const = default;
  text_range range;
  text_attribute_type type = text_attribute_type::none;
};

struct ipc_text {
  ipc_text() = default;
  explicit ipc_text(const std::wstring& str) : str(str) {}
  void clear() {
    str.clear();
    attributes.clear();
  }
  bool empty() const { return str.empty(); }
  bool operator==(const ipc_text&) const = default;
  std::wstring str;
  std::vector<text_attribute> attributes;
};

struct candidate_info {
  void clear() {
    current_page = 0;
    total_pages = 0;
    highlighted = 0;
    is_last_page = false;
    candies.clear();
    comments.clear();
    labels.clear();
  }
  bool empty() const { return candies.empty(); }
  bool operator==(const candidate_info& ci) const {
    return current_page == ci.current_page && total_pages == ci.total_pages &&
           highlighted == ci.highlighted && is_last_page == ci.is_last_page &&
           candies == ci.candies && comments == ci.comments &&
           labels == ci.labels;
  }
  int current_page = 0;
  bool is_last_page = false;
  int total_pages = 0;
  int highlighted = 0;
  std::vector<ipc_text> candies;
  std::vector<ipc_text> comments;
  std::vector<ipc_text> labels;
};

struct ipc_context {
  void clear() {
    preedit.clear();
    aux.clear();
    cinfo.clear();
  }
  bool empty() const { return preedit.empty() && aux.empty() && cinfo.empty(); }
  bool operator==(const ipc_context&) const = default;

  // Unlike empty(), this also considers candidate labels and comments.
  bool operator!() const {
    return empty() && cinfo.labels.empty() && cinfo.comments.empty();
  }
  ipc_text preedit;
  ipc_text aux;
  candidate_info cinfo;
};
// for icon type in tip
enum class icon_type : int { schema = 0, full_shape = 1 };
// 由ime管理
struct ipc_status {
  void reset() {
    schema_name.clear();
    schema_id.clear();
    ascii_mode = false;
    composing = false;
    disabled = false;
    full_shape = false;
    type = icon_type::schema;
  }
  bool operator==(const ipc_status&) const = default;
  // 輸入方案
  std::wstring schema_name;
  // 輸入方案 id
  std::wstring schema_id;
  // 轉換開關
  bool ascii_mode = false;
  // 寫作狀態
  bool composing = false;
  // 維護模式（暫停輸入功能）
  bool disabled = false;
  // 全角状态
  bool full_shape = false;
  // 图标类型, schema/full_shape
  icon_type type = icon_type::schema;
};

// 用於向前端告知設置信息
struct ipc_config {
  ipc_config() = default;
  void reset() { *this = ipc_config{}; }
  bool inline_preedit = false;
  bool discard_preedit_on_external_termination = false;
};

inline constexpr int inline_preedit_capable = 1;

struct ui_style {
  enum class anti_alias_mode : std::uint32_t {
    automatic = 0,
    cleartype = 1,
    grayscale = 2,
    aliased = 3,
    force_dword = 0xffffffffu
  };

  enum class preedit_mode : int { composition, preview, preview_all };
  enum class hover_mode : int { none, semi_hilite, hilite };
  enum class layout_kind : int {
    layout_vertical = 0,
    layout_horizontal,
    layout_vertical_text,
    layout_vertical_fullscreen,
    layout_horizontal_fullscreen,
    layout_vertical_text_fullscreen,
    layout_type_last
  };

  enum class layout_alignment : int {
    align_bottom = 0,
    align_center,
    align_top
  };

  // font face and font point settings
  std::wstring font_face;
  std::wstring label_font_face;
  std::wstring comment_font_face;
  int font_point = 0;
  int label_font_point = 0;
  int comment_font_point = 0;
  int candidate_abbreviate_length = 0;

  bool inline_preedit = false;
  bool display_tray_icon = false;
  bool ascii_tip_follow_cursor = false;
  bool paging_on_scroll = false;
  bool enhanced_position = false;
  bool click_to_capture = false;
  hover_mode hover_type = hover_mode::none;
  anti_alias_mode antialias_mode = anti_alias_mode::automatic;
  preedit_mode preedit_type = preedit_mode::composition;
  // custom icon settings
  std::wstring current_zhung_icon;
  std::wstring current_ascii_icon;
  std::wstring current_half_icon;
  std::wstring current_full_icon;
  // label format and mark_text
  std::wstring label_text_format = L"%s.";
  std::wstring mark_text;
  // layout relative parameters
  layout_kind layout_type = layout_kind::layout_vertical;
  layout_alignment align_type = layout_alignment::align_bottom;
  bool vertical_text_left_to_right = false;
  bool vertical_text_with_wrap = false;
  bool vertical_right_to_left = false;
  // layout, with key name like style/layout/...
  int min_width = 0;
  int max_width = 0;
  int min_height = 0;
  int max_height = 0;
  int border = 0;
  int margin_x = 0;
  int margin_y = 0;
  int spacing = 0;
  int candidate_spacing = 0;
  int hilite_spacing = 0;
  int hilite_padding_x = 0;
  int hilite_padding_y = 0;
  int round_corner = 0;
  int round_corner_ex = 0;
  int shadow_radius = 0;
  int shadow_offset_x = 0;
  int shadow_offset_y = 0;
  bool vertical_auto_reverse = false;
  // color scheme
  int text_color = 0;
  int candidate_text_color = 0;
  int candidate_back_color = 0;
  int candidate_shadow_color = 0;
  int candidate_border_color = 0;
  int label_text_color = 0;
  int comment_text_color = 0;
  int back_color = 0;
  int shadow_color = 0;
  int border_color = 0;
  int hilited_text_color = 0;
  int hilited_back_color = 0;
  int hilited_shadow_color = 0;
  int hilited_candidate_text_color = 0;
  int hilited_candidate_back_color = 0;
  int hilited_candidate_shadow_color = 0;
  int hilited_candidate_border_color = 0;
  int hilited_label_text_color = 0;
  int hilited_comment_text_color = 0;
  int hilited_mark_color = 0;
  int prevpage_color = 0;
  int nextpage_color = 0;
  // per client
  int client_caps = 0;
  int baseline = 0;
  int linespacing = 0;
  // Sent separately through config.reserve_mark_space to preserve the existing
  // serialized ui_style format.
  bool reserve_mark_space = false;
  // Optional config response extension, never part of the legacy archive.
  unsigned char independent_render_mode = 0;

  bool operator!=(const ui_style& st) const {
    return (
        reserve_mark_space != st.reserve_mark_space ||
        independent_render_mode != st.independent_render_mode ||
        align_type != st.align_type || antialias_mode != st.antialias_mode ||
        preedit_type != st.preedit_type || layout_type != st.layout_type ||
        vertical_text_left_to_right != st.vertical_text_left_to_right ||
        vertical_text_with_wrap != st.vertical_text_with_wrap ||
        vertical_right_to_left != st.vertical_right_to_left ||
        paging_on_scroll != st.paging_on_scroll || font_face != st.font_face ||
        label_font_face != st.label_font_face ||
        comment_font_face != st.comment_font_face ||
        hover_type != st.hover_type || font_point != st.font_point ||
        label_font_point != st.label_font_point ||
        comment_font_point != st.comment_font_point ||
        candidate_abbreviate_length != st.candidate_abbreviate_length ||
        inline_preedit != st.inline_preedit || mark_text != st.mark_text ||
        display_tray_icon != st.display_tray_icon ||
        ascii_tip_follow_cursor != st.ascii_tip_follow_cursor ||
        current_zhung_icon != st.current_zhung_icon ||
        current_ascii_icon != st.current_ascii_icon ||
        current_half_icon != st.current_half_icon ||
        current_full_icon != st.current_full_icon ||
        enhanced_position != st.enhanced_position ||
        click_to_capture != st.click_to_capture ||
        label_text_format != st.label_text_format ||
        min_width != st.min_width || max_width != st.max_width ||
        min_height != st.min_height || max_height != st.max_height ||
        border != st.border || margin_x != st.margin_x ||
        margin_y != st.margin_y || spacing != st.spacing ||
        candidate_spacing != st.candidate_spacing ||
        hilite_spacing != st.hilite_spacing ||
        hilite_padding_x != st.hilite_padding_x ||
        hilite_padding_y != st.hilite_padding_y ||
        round_corner != st.round_corner ||
        round_corner_ex != st.round_corner_ex ||
        shadow_radius != st.shadow_radius ||
        shadow_offset_x != st.shadow_offset_x ||
        shadow_offset_y != st.shadow_offset_y ||
        vertical_auto_reverse != st.vertical_auto_reverse ||
        baseline != st.baseline || linespacing != st.linespacing ||
        text_color != st.text_color ||
        candidate_text_color != st.candidate_text_color ||
        candidate_back_color != st.candidate_back_color ||
        candidate_shadow_color != st.candidate_shadow_color ||
        candidate_border_color != st.candidate_border_color ||
        hilited_candidate_border_color != st.hilited_candidate_border_color ||
        label_text_color != st.label_text_color ||
        comment_text_color != st.comment_text_color ||
        back_color != st.back_color || shadow_color != st.shadow_color ||
        border_color != st.border_color ||
        hilited_text_color != st.hilited_text_color ||
        hilited_back_color != st.hilited_back_color ||
        hilited_shadow_color != st.hilited_shadow_color ||
        hilited_candidate_text_color != st.hilited_candidate_text_color ||
        hilited_candidate_back_color != st.hilited_candidate_back_color ||
        hilited_candidate_shadow_color != st.hilited_candidate_shadow_color ||
        hilited_label_text_color != st.hilited_label_text_color ||
        hilited_comment_text_color != st.hilited_comment_text_color ||
        hilited_mark_color != st.hilited_mark_color ||
        prevpage_color != st.prevpage_color ||
        nextpage_color != st.nextpage_color || client_caps != st.client_caps);
  }
};
}  // namespace weasel
