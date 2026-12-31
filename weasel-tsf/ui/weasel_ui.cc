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
  destroy(true);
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
ui_callback& candidate_ui::callback() {
  return model_->callback;
}
void candidate_ui::set_ui_callback(const ui_callback& func) {
  model_->callback = func;
}
bool& candidate_ui::in_server() {
  return model_->in_server;
}

BOOL candidate_ui::is_counting_down() const {
  return panel_ && panel_->is_counting_down();
}

BOOL candidate_ui::is_shown() const {
  const auto panel = panel_;
  return panel && panel->is_window() && panel->is_shown();
}

void candidate_ui::update_input_position(const RECT& rc) {
  if (const auto panel = panel_; panel && panel->is_window())
    panel->move_to(rc);
}

void candidate_ui::update(const ipc_context& ctx, const ipc_status& status) {
  const auto panel = panel_;
  auto& model = *model_;
  if (model.context == ctx && model.status == status) {
    if (panel && panel->needs_refresh() && panel->is_window())
      panel->refresh();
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
  if (panel && panel->is_window())
    panel->refresh();
}

void candidate_ui::set_vello_requested(bool enabled,
                                       std::string_view gpu_backend) {
  graphics::set_vello_requested(
      enabled, rust::Str(gpu_backend.data(), gpu_backend.size()));
}

void candidate_ui::refresh() {
  if (const auto panel = panel_; panel && panel->is_window())
    panel->refresh();
}

void candidate_ui::reposition_preview() {
  if (const auto panel = panel_; panel && panel->is_window())
    panel->reposition_preview();
}

void candidate_ui::show_with_timeout(size_t millisec) {
  if (const auto panel = panel_)
    panel->show_with_timeout(millisec);
}

void candidate_ui::show() {
  if (const auto panel = panel_; panel && panel->is_window())
    panel->show_window(SW_SHOWNA);
}

void candidate_ui::hide() {
  if (const auto panel = panel_; panel && panel->is_window())
    panel->show_window(SW_HIDE);
}

void candidate_ui::destroy(bool full) {
  // Detach the old panel before any call that may dispatch Windows messages.
  // A reentrant create() must not accidentally be reset by this operation.
  const auto panel = full ? std::exchange(panel_, {}) : panel_;
  if (!panel)
    return;
  if (panel->is_window())
    panel->destroy_window();
  if (full)
    panel->release_all_resources();
}

bool candidate_ui::create(HWND parent, bool preview_mode) {
  if (!panel_)
    panel_ = std::make_shared<weasel_panel>(model_);
  const auto panel = panel_;
  return panel->create(parent, preview_mode);
}

bool candidate_ui::is_reversed() {
  return panel_ && panel_->is_reversed();
}

HWND candidate_ui::hwnd() {
  return panel_ && panel_->is_window() ? panel_->hwnd() : nullptr;
}
}  // namespace weasel
