#include "../../weasel-tsf/ui/weasel_panel.h"
#include "legacy/candidate_frame.h"

namespace weasel {
std::shared_ptr<const candidate_frame> weasel_panel::current_frame() const {
  if (!native_->has_frame())
    return {};
  auto frame = native_->clone_frame();
  auto geometry = project_native_layout(frame->layout());
  const auto revision = frame->revision();
  const auto hidden = frame->hidden();
  const auto scale = frame->dpi_scale();
  return std::make_shared<const candidate_frame>(
      frame_projection{model_->context, model_->status, model_->style,
                       std::move(geometry), revision, hidden, scale},
      std::move(frame));
}
}  // namespace weasel
