#include "Layout.h"
#include "weasel_layout_bridge.h"
using namespace weasel;

Layout::Layout(const UIStyle& style,
               const Context& context,
               const Status& status,
               layout_metrics& metrics)
    : _style(style),
      _metrics(metrics),
      status_icon_size(metrics.status_icon_size()),
      _context(context),
      _status(status),
      candidates(_context.cinfo.candies),
      labels(_context.cinfo.labels),
      comments(_context.cinfo.comments),
      id((_context.cinfo.highlighted >= 0 &&
          _context.cinfo.highlighted <
              min_value((int)_context.cinfo.candies.size(),
                        max_candidate_count))
             ? _context.cinfo.highlighted
             : 0),
      candidates_count(min_value((int)candidates.size(), max_candidate_count)),
      labelFontValid(!!(_style.label_font_point > 0)),
      textFontValid(!!(_style.font_point > 0)),
      cmtFontValid(!!(_style.comment_font_point > 0)) {
  {
    const float scale = metrics.dpi_scale();
    _style.min_width = (int)(_style.min_width * scale);
    _style.min_height = (int)(_style.min_height * scale);
    _style.max_width = (int)(_style.max_width * scale);
    _style.max_height = (int)(_style.max_height * scale);
    _style.border = (int)(_style.border * scale);
    _style.margin_x = (int)(_style.margin_x * scale);
    _style.margin_y = (int)(_style.margin_y * scale);
    _style.spacing = (int)(_style.spacing * scale);
    _style.candidate_spacing = (int)(_style.candidate_spacing * scale);
    _style.hilite_spacing = (int)(_style.hilite_spacing * scale);
    _style.hilite_padding_x = (int)(_style.hilite_padding_x * scale);
    _style.hilite_padding_y = (int)(_style.hilite_padding_y * scale);
    _style.round_corner = (int)(_style.round_corner * scale);
    _style.round_corner_ex = (int)(_style.round_corner_ex * scale);
    _style.shadow_radius = (int)(_style.shadow_radius * scale);
    _style.shadow_offset_x = (int)(_style.shadow_offset_x * scale);
    _style.shadow_offset_y = (int)(_style.shadow_offset_y * scale);
  }
  const auto insets = layout_data::panel_insets(
      {_style.margin_x, _style.margin_y},
      {_style.hilite_padding_x, _style.hilite_padding_y},
      {_style.shadow_offset_x, _style.shadow_offset_y}, _style.shadow_radius,
      _style.border);
  real_margin_x = insets.margin_x;
  real_margin_y = insets.margin_y;
  offsetX = insets.offset_x;
  offsetY = insets.offset_y;
}
