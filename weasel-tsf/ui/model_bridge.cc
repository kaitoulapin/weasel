module;
#include "weasel_layout_bridge.h"
#include <WeaselIPCData.h>

module weasel.tsf.ui_projection;

import weasel.style.snapshot;

namespace weasel {
namespace {
layout_data::FrameRange frame_range(const text_range& range) {
  return {range.start, range.end, range.cursor};
}

layout_data::FrameText frame_text(const ipc_text& text) {
  layout_data::FrameText owned{.text = style_data::utf16_text(text.str)};
  owned.attributes.reserve(text.attributes.size());
  for (const auto& attribute : text.attributes)
    owned.attributes.push_back(
        {frame_range(attribute.range), static_cast<int>(attribute.type)});
  return owned;
}

rust::Vec<layout_data::FrameText> frame_texts(
    const std::vector<ipc_text>& texts) {
  rust::Vec<layout_data::FrameText> owned;
  owned.reserve(texts.size());
  for (const auto& text : texts)
    owned.push_back(frame_text(text));
  return owned;
}

}  // namespace

layout_data::FrameContent project_frame_content(const ipc_context& context) {
  const auto& page = context.cinfo;
  return {
      .preedit = frame_text(context.preedit),
      .auxiliary = frame_text(context.aux),
      .current_page = page.current_page,
      .total_pages = page.total_pages,
      .highlighted = page.highlighted,
      .last_page = page.is_last_page,
      .candidates = frame_texts(page.candies),
      .labels = frame_texts(page.labels),
      .comments = frame_texts(page.comments),
  };
}

layout_data::FrameStatus project_frame_status(const ipc_status& status) {
  return {
      .schema_id = style_data::utf16_text(status.schema_id),
      .schema_name = style_data::utf16_text(status.schema_name),
      .ascii_mode = status.ascii_mode,
      .composing = status.composing,
      .disabled = status.disabled,
      .full_shape = status.full_shape,
      .icon_type = static_cast<int>(status.type),
  };
}

}  // namespace weasel
