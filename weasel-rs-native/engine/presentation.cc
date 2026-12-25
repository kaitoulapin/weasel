module;
#include <weasel_engine_abi.h>
#include <windows.h>
#include <WeaselIPC.h>
#include <WeaselUI.h>
#include <weasel_style_bridge.h>

module weasel.engine.native;
import std;
import weasel.engine.adapter;
import weasel.style.snapshot;
import weasel.text;

using namespace weasel;

void native_engine_handler::update_ui(ipc_session_id ipc_id, bool adding) {
  // if ui_ nullptr, update_ui meaningless
  if (!ui_)
    return;

  Status& weasel_status = ui_->status();
  Context weasel_context;

  RimeSessionId session_id = to_session_id(ipc_id);

  if (ipc_id == 0)
    weasel_status.disabled = is_disabled();

  get_status(weasel_status, ipc_id, session_id, weasel_context);

  auto& session_style = get_session_style(ipc_id);
  if (engine::get_option(state_.engine, session_id, "inline_preedit"))
    session_style.client_caps |= INLINE_PREEDIT_CAPABLE;
  else
    session_style.client_caps &= ~INLINE_PREEDIT_CAPABLE;

  if (!show_message(weasel_context, weasel_status, adding)) {
    ui_->Hide();
    ui_->Update(weasel_context, weasel_status);
  }

  refresh_tray_icon(session_id);
}

bool native_engine_handler::show_message(Context& ctx,
                                         Status& status,
                                         bool adding) {
  bool show = false;
  int timeout = 0;
  const auto counter = ui_->IsCountingDown();
  engine::with_notice(state_.presentation, state_.policy, state_.engine, adding,
                      counter, [&](const WeaselNoticeView& notification) {
                        show = notification.show != 0;
                        timeout = notification.timeout;
                        switch (notification.notice) {
                          case WeaselNotice::DeployStart:
                            ctx.aux.str = deploy_start_;
                            break;
                          case WeaselNotice::DeploySuccess:
                            ctx.aux.str = deploy_success_;
                            break;
                          case WeaselNotice::DeployFailure:
                            ctx.aux.str = deploy_failure_;
                            break;
                          case WeaselNotice::Schema:
                            ctx.aux.str = status.schema_name;
                            break;
                          case WeaselNotice::Option:
                            status.type = SCHEMA;
                            ctx.aux.str = u8tow(notification.label);
                            break;
                          case WeaselNotice::Ascii:
                            status.type = SCHEMA;
                            break;
                          case WeaselNotice::FullShape:
                            status.type = FULL_SHAPE;
                            ctx.aux.str = u8tow(notification.label);
                            break;
                          case WeaselNotice::None:
                            break;
                        }
                      });
  if (show) {
    ui_->Update(ctx, status);
    // For icon-only notifications, status/context may be unchanged and Update()
    // can early-return; force a refresh before showing timeout tip.
    ui_->Refresh();
    if (timeout)
      ui_->ShowWithTimeout(timeout);
    return true;
  } else {
    return ui_->IsCountingDown();
  }
}
void native_engine_handler::get_status(Status& stat,
                                       ipc_session_id ipc_id,
                                       RimeSessionId session_id,
                                       Context& ctx) {
  auto& session_style = get_session_style(ipc_id);
  engine::with_status(
      state_.presentation, state_.registry, state_.engine, ipc_id, session_id,
      [&](const WeaselStatusView& status, WeaselSchemaChange change) {
        stat.schema_name = u8tow(status.schema_name ? status.schema_name : "");
        stat.schema_id = u8tow(status.schema_id ? status.schema_id : "");
        stat.ascii_mode = !!status.ascii_mode;
        stat.composing = !!status.composing;
        stat.disabled = !!status.disabled;
        stat.full_shape = !!status.full_shape;
        if (change == WeaselSchemaChange::Reload) {
          bool inline_preedit = session_style.values.inline_preedit;
          load_schema_specific_settings(ipc_id, status.schema_id);
          load_app_inline_preedit(ipc_id, true);
          if (session_style.values.inline_preedit != inline_preedit)
            // in case of inline_preedit set in schema
            update_inline_preedit_status(ipc_id);
          // refresh icon after schema changed
          refresh_tray_icon(session_id);
          ui_->style() = style_data::render_style(session_style);
          ui_->style().independent_render_mode = independent_render_mode_;
          const int timeout =
              engine::get_schema_timeout(state_.presentation, state_.policy);
          if (timeout) {
            ctx.aux.str = stat.schema_name;
            ui_->Update(ctx, stat);
            ui_->ShowWithTimeout(timeout);
          }
        }
      });
}
