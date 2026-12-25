#include "WeaselPanel.h"
#include "ui_model.h"
#include "weasel_graphics_bridge.h"

#include <utility>

namespace weasel {
UI::UI() : model_(std::make_shared<ui_model>()) {}
UI::~UI() {
  model_->callback = {};
  Destroy(true);
}

Context& UI::ctx() {
  return model_->context;
}
Status& UI::status() {
  return model_->status;
}
UIStyle& UI::style() {
  return model_->style;
}
UIStyle& UI::ostyle() {
  return model_->previous_style;
}
UICallbackFunc& UI::uiCallback() {
  return model_->callback;
}
void UI::SetUICallBack(const UICallbackFunc& func) {
  model_->callback = func;
}
bool& UI::InServer() {
  return model_->in_server;
}

BOOL UI::IsCountingDown() const {
  return panel_ && panel_->IsCountingDown();
}

BOOL UI::IsShown() const {
  const auto panel = panel_;
  return panel && panel->IsWindow() && ::IsWindowVisible(panel->hwnd());
}

void UI::UpdateInputPosition(const RECT& rc) {
  if (const auto panel = panel_; panel && panel->IsWindow())
    panel->MoveTo(rc);
}

void UI::Update(const Context& ctx, const Status& status) {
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

void UI::set_vello_requested(bool enabled, std::string_view gpu_backend) {
  graphics::set_vello_requested(
      enabled, rust::Str(gpu_backend.data(), gpu_backend.size()));
}

void UI::Refresh() {
  if (const auto panel = panel_; panel && panel->IsWindow())
    panel->Refresh();
}

void UI::RepositionPreview() {
  if (const auto panel = panel_; panel && panel->IsWindow())
    panel->RepositionPreview();
}

void UI::ShowWithTimeout(size_t millisec) {
  if (const auto panel = panel_)
    panel->ShowWithTimeout(millisec);
}

void UI::Show() {
  if (const auto panel = panel_; panel && panel->IsWindow())
    panel->ShowWindow(SW_SHOWNA);
}

void UI::Hide() {
  if (const auto panel = panel_; panel && panel->IsWindow())
    panel->ShowWindow(SW_HIDE);
}

void UI::Destroy(bool full) {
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

bool UI::Create(HWND parent, bool preview_mode) {
  if (!panel_)
    panel_ = std::make_shared<WeaselPanel>(model_);
  const auto panel = panel_;
  panel->SetPreviewMode(preview_mode);
  return panel->Create(parent, preview_mode);
}

bool UI::GetIsReposition() {
  return panel_ && panel_->GetIsReposition();
}

HWND UI::hwnd() {
  return panel_ && panel_->IsWindow() ? panel_->hwnd() : nullptr;
}
}  // namespace weasel
