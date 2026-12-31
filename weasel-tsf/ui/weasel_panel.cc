#include "weasel_panel.h"
#include "panel_dispatch.h"

import weasel.tsf.ui_projection;

import weasel.style.snapshot;

using namespace weasel;

weasel_panel::weasel_panel(std::shared_ptr<ui_model> model)
    : model_(std::move(model)),
      callback_(std::make_shared<panel::panel_dispatch>(model_)),
      native_(panel::new_tip_panel(callback_)) {}
weasel_panel::~weasel_panel() = default;

void weasel_panel::sync() {
  const auto& m = *model_;
  if (!content_ || !status_ || *content_ != m.context ||
      !(*status_ == m.status)) {
    content_ = m.context;
    status_ = m.status;
    native_->set_content(project_frame_content(m.context),
                         project_frame_status(m.status));
  }
  if (!style_ || *style_ != m.style || in_server_ != m.in_server) {
    style_ = m.style;
    in_server_ = m.in_server;
    native_->set_style(style_data::capture_style(m.style),
                       m.style.independent_render_mode, m.in_server);
  }
}

bool weasel_panel::needs_refresh() const {
  return !content_ || !status_ || !style_ || *content_ != model_->context ||
         !(*status_ == model_->status) || *style_ != model_->style ||
         in_server_ != model_->in_server || native_->needs_refresh();
}
BOOL weasel_panel::create(HWND parent, bool preview_mode) {
  callback_->bind(weak_from_this());
  sync();
  // The CXX bridge represents a native HWND by its pointer-sized integer.
  // NOLINTNEXTLINE(cppcoreguidelines-pro-type-reinterpret-cast)
  const auto parent_handle = reinterpret_cast<std::intptr_t>(parent);
  const auto created = native_->create_panel(parent_handle, preview_mode);
  if (created && !native_->external_mode())
    model_->previous_style = model_->style;
  return created;
}
void weasel_panel::refresh() {
  sync();
  native_->refresh();
  if (!native_->external_mode())
    model_->previous_style = model_->style;
}
void weasel_panel::move_to(RECT rc) {
  sync();
  native_->move_to({rc.left, rc.top, rc.right, rc.bottom});
}
void weasel_panel::show_window(int command) {
  sync();
  native_->show_panel(command);
}
void weasel_panel::show_with_timeout(size_t millisec) {
  sync();
  native_->show_with_timeout(static_cast<UINT>(millisec));
}
void weasel_panel::destroy_window() {
  native_->destroy_panel();
}
void weasel_panel::release_all_resources() {
  native_->release_all();
}
void weasel_panel::reposition_preview() {
  native_->reposition_preview_panel();
}
BOOL weasel_panel::is_window() const {
  return hwnd() && ::IsWindow(hwnd());
}
HWND weasel_panel::hwnd() const {
  // Reconstruct the HWND from the pointer-sized CXX bridge value.
  // NOLINTNEXTLINE(cppcoreguidelines-pro-type-reinterpret-cast)
  return reinterpret_cast<HWND>(native_->window());
}
bool weasel_panel::is_shown() const {
  return native_->shown();
}
bool weasel_panel::is_reversed() const {
  return native_->reversed();
}
bool weasel_panel::is_counting_down() const {
  return native_->counting_down_panel();
}

bool panel::panel_dispatch::composing() const noexcept {
  const auto model = model_.lock();
  return model && model->status.composing;
}
bool panel::panel_dispatch::action(layout_data::CandidateAction action,
                                   std::size_t index) const noexcept {
  using action_type = layout_data::CandidateAction;
  const auto owner = owner_.lock();
  if (const auto model = model_.lock(); owner && model && model->callback) {
    try {
      const auto callback = model->callback;
      switch (action) {
        case action_type::Select:
          callback(&index, nullptr, nullptr, nullptr);
          break;
        case action_type::Highlight:
          callback(nullptr, &index, nullptr, nullptr);
          break;
        case action_type::PreviousPage:
        case action_type::NextPage: {
          bool next = action == action_type::NextPage;
          callback(nullptr, nullptr, &next, nullptr);
          break;
        }
        case action_type::ScrollUp:
        case action_type::ScrollDown: {
          bool down = action == action_type::ScrollDown;
          callback(nullptr, nullptr, nullptr, &down);
          break;
        }
        default:
          return false;
      }
      return true;
    } catch (...) {
      // Native exceptions cannot cross the Win32 / Rust boundary.
    }
  }
  return false;
}
