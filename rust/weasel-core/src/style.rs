#![forbid(unsafe_code)]

mod color;
mod resolve;

#[cfg(test)]
mod tests;

pub use color::{ColorFormat, parse_color};
pub use resolve::{Config, apply_colors, apply_style};

/// The subset of UIStyle owned by the configuration resolver. The native UI,
/// IPC representation and values maintained by the session are kept outside it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StyleValues {
    pub font_point: i32,
    pub label_font_point: i32,
    pub comment_font_point: i32,
    pub candidate_abbreviate_length: i32,
    pub baseline: i32,
    pub linespacing: i32,
    pub min_width: i32,
    pub max_width: i32,
    pub min_height: i32,
    pub max_height: i32,
    pub border: i32,
    pub margin_x: i32,
    pub margin_y: i32,
    pub spacing: i32,
    pub candidate_spacing: i32,
    pub hilite_spacing: i32,
    pub hilite_padding_x: i32,
    pub hilite_padding_y: i32,
    pub round_corner: i32,
    pub round_corner_ex: i32,
    pub shadow_radius: i32,
    pub shadow_offset_x: i32,
    pub shadow_offset_y: i32,
    pub inline_preedit: bool,
    pub display_tray_icon: bool,
    pub ascii_tip_follow_cursor: bool,
    pub paging_on_scroll: bool,
    pub enhanced_position: bool,
    pub click_to_capture: bool,
    pub vertical_text_left_to_right: bool,
    pub vertical_text_with_wrap: bool,
    pub vertical_right_to_left: bool,
    pub vertical_auto_reverse: bool,
    pub reserve_mark_space: bool,
    pub layout_type: i32,
    pub align_type: i32,
    pub hover_type: i32,
    pub antialias_mode: i32,
    pub preedit_type: i32,
    pub text_color: u32,
    pub candidate_text_color: u32,
    pub candidate_back_color: u32,
    pub candidate_shadow_color: u32,
    pub candidate_border_color: u32,
    pub label_text_color: u32,
    pub comment_text_color: u32,
    pub back_color: u32,
    pub shadow_color: u32,
    pub border_color: u32,
    pub hilited_text_color: u32,
    pub hilited_back_color: u32,
    pub hilited_shadow_color: u32,
    pub hilited_candidate_text_color: u32,
    pub hilited_candidate_back_color: u32,
    pub hilited_candidate_shadow_color: u32,
    pub hilited_candidate_border_color: u32,
    pub hilited_label_text_color: u32,
    pub hilited_comment_text_color: u32,
    pub hilited_mark_color: u32,
    pub prevpage_color: u32,
    pub nextpage_color: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Style {
    pub values: StyleValues,
    pub font_face: Vec<u16>,
    pub label_font_face: Vec<u16>,
    pub comment_font_face: Vec<u16>,
    pub label_text_format: Vec<u16>,
    pub mark_text: Vec<u16>,
}
