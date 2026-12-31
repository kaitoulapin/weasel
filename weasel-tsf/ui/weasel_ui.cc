module;
#include "weasel_panel.h"
#include "ui_model.h"
#include "weasel_graphics_bridge.h"

#include <utility>

module weasel.tsf.ui;
import std;

namespace weasel {
candidate_ui::candidate_ui() : model_(std::make_shared<ui_model>()) {}
candidate_ui::~candidate_ui() {
  model_->callback = {};
  Destroy(true);
}

ipc_context& candidate_ui::ctx() {
  return model_->context;
}
ipc_status& candidate_ui::status() {
  return model_->status;
}
ui_style& candidate_ui::style() {
  return model_->style;
}
ui_style& candidate_ui::ostyle() {
  return model_->previous_style;
}
ui_callback& candidate_ui::uiCallback() {
  return model_->callback;
}
void candidate_ui::SetUICallBack(const ui_callback& func) {
  model_->callback = func;
}
bool& candidate_ui::InServer() {
  return model_->in_server;
}

BOOL candidate_ui::IsCountingDown() const {
  return panel_ && panel_->IsCountingDown();
}

BOOL candidate_ui::IsShown() const {
  const auto panel = panel_;
  return panel && panel->IsWindow() && panel->IsShown();
}

void candidate_ui::UpdateInputPosition(const RECT& rc) {
  if (const auto panel = panel_; panel && panel->IsWindow())
    panel->MoveTo(rc);
}

void candidate_ui::Update(const ipc_context& ctx, const ipc_status& status) {
  const auto panel = panel_;
  auto& model = *model_;
  if (model.context == ctx && model.status == status) {
    if (panel && panel->NeedsRefresh() && panel->IsWindow())
      panel->Refresh();
    return;
  }
  model.context = ctx;
  model.status = status;
  if (model.style.candidate_abbreviate_length > 0) {
    const auto length =
        static_cast<std::size_t>(model.style.candidate_abbreviate_length);
    for (auto& candidate : model.context.cinfo.candies) {
      if (candidate.str.length() > length)
        candidate.str = candidate.str.substr(0, length - 1) + L"..." +
                        candidate.str.substr(candidate.str.length() - 1);
    }
  }
  if (panel && panel->IsWindow())
    panel->Refresh();
}

void candidate_ui::set_vello_requested(bool enabled,
                                       std::string_view gpu_backend) {
  graphics::set_vello_requested(
      enabled, rust::Str(gpu_backend.data(), gpu_backend.size()));
}

void candidate_ui::Refresh() {
  if (const auto panel = panel_; panel && panel->IsWindow())
    panel->Refresh();
}

void candidate_ui::RepositionPreview() {
  if (const auto panel = panel_; panel && panel->IsWindow())
    panel->RepositionPreview();
}

void candidate_ui::ShowWithTimeout(size_t millisec) {
  if (const auto panel = panel_)
    panel->ShowWithTimeout(millisec);
}

void candidate_ui::Show() {
  if (const auto panel = panel_; panel && panel->IsWindow())
    panel->ShowWindow(SW_SHOWNA);
}

void candidate_ui::Hide() {
  if (const auto panel = panel_; panel && panel->IsWindow())
    panel->ShowWindow(SW_HIDE);
}

void candidate_ui::Destroy(bool full) {
  // Detach the old panel before any call that may dispatch Windows messages.
  // A reentrant Create() must not accidentally be reset by this operation.
  const auto panel = full ? std::exchange(panel_, {}) : panel_;
  if (!panel)
    return;
  if (panel->IsWindow())
    panel->DestroyWindow();
  if (full)
    panel->ReleaseAllResources();
}

bool candidate_ui::Create(HWND parent, bool preview_mode) {
  if (!panel_)
    panel_ = std::make_shared<WeaselPanel>(model_);
  const auto panel = panel_;
  return panel->Create(parent, preview_mode);
}

bool candidate_ui::GetIsReposition() {
  return panel_ && panel_->GetIsReposition();
}

HWND candidate_ui::hwnd() {
  return panel_ && panel_->IsWindow() ? panel_->hwnd() : nullptr;
}
}  // namespace weasel
