#include "stdafx.h"
#include <RimeWithWeasel.h>
#include <weasel_engine_snapshot.h>
#include <WeaselUtility.h>

import weasel.text;

using namespace weasel;

void RimeWithWeaselHandler::_UpdateUI(WeaselSessionId ipc_id) {
  // if m_ui nullptr, _UpdateUI meaningless
  if (!m_ui)
    return;

  Status& weasel_status = m_ui->status();
  Context weasel_context;

  RimeSessionId session_id = to_session_id(ipc_id);

  if (ipc_id == 0)
    weasel_status.disabled = m_disabled;

  _GetStatus(weasel_status, ipc_id, weasel_context);

  auto& session_style = get_session_style(ipc_id);
  if (weasel_engine_option(m_engine.get(), session_id, "inline_preedit"))
    session_style.client_caps |= INLINE_PREEDIT_CAPABLE;
  else
    session_style.client_caps &= ~INLINE_PREEDIT_CAPABLE;

  if (!_ShowMessage(weasel_context, weasel_status)) {
    m_ui->Hide();
    m_ui->Update(weasel_context, weasel_status);
  }

  _RefreshTrayIcon(session_id);
}

bool RimeWithWeaselHandler::_ShowMessage(Context& ctx, Status& status) {
  int show = 0;
  const auto counter = m_ui->IsCountingDown();
  engine::WithNotification(
      m_engine.get(), [&](const WeaselNotificationView& notification) {
        const auto notice = weasel_policy_notice(
            m_policy.get(), notification.kind, notification.value,
            notification.option_name, m_adding_session, counter, &show);
        switch (notice) {
          case WeaselNotice::DeployStart:
            ctx.aux.str = m_deploy_start;
            break;
          case WeaselNotice::DeploySuccess:
            ctx.aux.str = m_deploy_success;
            break;
          case WeaselNotice::DeployFailure:
            ctx.aux.str = m_deploy_failure;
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
    m_ui->Update(ctx, status);
    // For icon-only notifications, status/context may be unchanged and Update()
    // can early-return; force a refresh before showing timeout tip.
    m_ui->Refresh();
    if (m_show_notifications_time)
      m_ui->ShowWithTimeout(m_show_notifications_time);
    return true;
  } else {
    return m_ui->IsCountingDown();
  }
}
void RimeWithWeaselHandler::_GetStatus(Status& stat,
                                       WeaselSessionId ipc_id,
                                       Context& ctx) {
  auto& session_style = get_session_style(ipc_id);
  RimeSessionId session_id = to_session_id(ipc_id);
  engine::WithStatus(
      m_engine.get(), session_id, [&](const WeaselStatusView& status) {
        std::string schema_id = "";
        if (status.schema_id)
          schema_id = status.schema_id;
        stat.schema_name = u8tow(status.schema_name ? status.schema_name : "");
        stat.schema_id = u8tow(status.schema_id ? status.schema_id : "");
        stat.ascii_mode = !!status.ascii_mode;
        stat.composing = !!status.composing;
        stat.disabled = !!status.disabled;
        stat.full_shape = !!status.full_shape;
        if (schema_id != m_last_schema_id) {
          weasel_sessions_set_synced(m_sessions.get(), ipc_id, false);
          m_last_schema_id = schema_id;
          if (schema_id != ".default") {  // don't load for schema select menu
            bool inline_preedit = session_style.inline_preedit;
            _LoadSchemaSpecificSettings(ipc_id, schema_id);
            _LoadAppInlinePreeditSet(ipc_id, true);
            if (session_style.inline_preedit != inline_preedit)
              // in case of inline_preedit set in schema
              _UpdateInlinePreeditStatus(ipc_id);
            // refresh icon after schema changed
            _RefreshTrayIcon(session_id);
            m_ui->style() = session_style;
            if (weasel_policy_schema_notice(m_policy.get()) &&
                m_show_notifications_time > 0) {
              ctx.aux.str = stat.schema_name;
              m_ui->Update(ctx, stat);
              m_ui->ShowWithTimeout(m_show_notifications_time);
            }
          }
        }
      });
}
