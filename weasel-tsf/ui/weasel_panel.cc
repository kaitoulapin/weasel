#include "weasel_panel.h"
#include "panel_dispatch.h"

import weasel.tsf.ui_projection;

import weasel.style.snapshot;

using namespace weasel;

WeaselPanel::WeaselPanel(std::shared_ptr<ui_model> model)
    : model_(std::move(model)),
      callback_(std::make_shared<panel::PanelDispatch>(model_)),
      native_(panel::new_tip_panel(callback_)) {}
WeaselPanel::~WeaselPanel() = default;

void WeaselPanel::Sync() {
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

bool WeaselPanel::NeedsRefresh() const {
  return !content_ || !status_ || !style_ || *content_ != model_->context ||
         !(*status_ == model_->status) || *style_ != model_->style ||
         in_server_ != model_->in_server || native_->needs_refresh();
}
BOOL WeaselPanel::Create(HWND parent, bool preview_mode) {
  callback_->bind(weak_from_this());
  Sync();
  // NOLINTNEXTLINE(cppcoreguidelines-pro-type-reinterpret-cast)
  const auto created = native_->create_panel(
      reinterpret_cast<std::intptr_t>(parent), preview_mode);
  if (created && !native_->external_mode())
    model_->previous_style = model_->style;
  return created;
}
void WeaselPanel::Refresh() {
  Sync();
  native_->refresh();
  if (!native_->external_mode())
    model_->previous_style = model_->style;
}
void WeaselPanel::MoveTo(RECT rc) {
  Sync();
  native_->move_to({rc.left, rc.top, rc.right, rc.bottom});
}
void WeaselPanel::ShowWindow(int command) {
  Sync();
  native_->show_panel(command);
}
void WeaselPanel::ShowWithTimeout(size_t millisec) {
  Sync();
  native_->show_with_timeout(static_cast<UINT>(millisec));
}
void WeaselPanel::DestroyWindow() {
  native_->destroy_panel();
}
void WeaselPanel::ReleaseAllResources() {
  native_->release_all();
}
void WeaselPanel::RepositionPreview() {
  native_->reposition_preview_panel();
}
BOOL WeaselPanel::IsWindow() const {
  return hwnd() && ::IsWindow(hwnd());
}
HWND WeaselPanel::hwnd() const {
  // NOLINTNEXTLINE(cppcoreguidelines-pro-type-reinterpret-cast)
  return reinterpret_cast<HWND>(native_->window());
}
bool WeaselPanel::IsShown() const {
  return native_->shown();
}
bool WeaselPanel::GetIsReposition() const {
  return native_->reversed();
}
bool WeaselPanel::IsCountingDown() const {
  return native_->counting_down_panel();
}

bool panel::PanelDispatch::composing() const noexcept {
  const auto model = model_.lock();
  return model && model->status.composing;
}
bool panel::PanelDispatch::action(layout_data::CandidateAction action,
                                  std::size_t index) const noexcept {
  using Action = layout_data::CandidateAction;
  const auto owner = owner_.lock();
  if (const auto model = model_.lock(); owner && model && model->callback) {
    try {
      const auto callback = model->callback;
      switch (action) {
        case Action::Select:
          callback(&index, nullptr, nullptr, nullptr);
          break;
        case Action::Highlight:
          callback(nullptr, &index, nullptr, nullptr);
          break;
        case Action::PreviousPage:
        case Action::NextPage: {
          bool next = action == Action::NextPage;
          callback(nullptr, nullptr, &next, nullptr);
          break;
        }
        case Action::ScrollUp:
        case Action::ScrollDown: {
          bool down = action == Action::ScrollDown;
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
