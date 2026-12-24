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

void native_engine_handler::_UpdateUI(WeaselSessionId ipc_id, bool adding) {
  // if m_ui nullptr, _UpdateUI meaningless
  if (!m_ui)
    return;

  Status& weasel_status = m_ui->status();
  Context weasel_context;

  RimeSessionId session_id = to_session_id(ipc_id);

  if (ipc_id == 0)
    weasel_status.disabled = _IsDisabled();

  _GetStatus(weasel_status, ipc_id, session_id, weasel_context);

  auto& session_style = get_session_style(ipc_id);
  if (engine::get_option(m_state.engine, session_id, "inline_preedit"))
    session_style.client_caps |= INLINE_PREEDIT_CAPABLE;
  else
    session_style.client_caps &= ~INLINE_PREEDIT_CAPABLE;

  if (!_ShowMessage(weasel_context, weasel_status, adding)) {
    m_ui->Hide();
    m_ui->Update(weasel_context, weasel_status);
  }

  _RefreshTrayIcon(session_id);
}

bool native_engine_handler::_ShowMessage(Context& ctx,
                                         Status& status,
                                         bool adding) {
  bool show = false;
  int timeout = 0;
  const auto counter = m_ui->IsCountingDown();
  engine::with_notice(m_state.presentation, m_state.policy, m_state.engine,
                      adding, counter,
                      [&](const WeaselNoticeView& notification) {
                        show = notification.show != 0;
                        timeout = notification.timeout;
                        switch (notification.notice) {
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
    if (timeout)
      m_ui->ShowWithTimeout(timeout);
    return true;
  } else {
    return m_ui->IsCountingDown();
  }
}
void native_engine_handler::_GetStatus(Status& stat,
                                       WeaselSessionId ipc_id,
                                       RimeSessionId session_id,
                                       Context& ctx) {
  auto& session_style = get_session_style(ipc_id);
  engine::with_status(
      m_state.presentation, m_state.registry, m_state.engine, ipc_id,
      session_id,
      [&](const WeaselStatusView& status, WeaselSchemaChange change) {
        stat.schema_name = u8tow(status.schema_name ? status.schema_name : "");
        stat.schema_id = u8tow(status.schema_id ? status.schema_id : "");
        stat.ascii_mode = !!status.ascii_mode;
        stat.composing = !!status.composing;
        stat.disabled = !!status.disabled;
        stat.full_shape = !!status.full_shape;
        if (change == WeaselSchemaChange::Reload) {
          bool inline_preedit = session_style.values.inline_preedit;
          _LoadSchemaSpecificSettings(ipc_id, status.schema_id);
          _LoadAppInlinePreeditSet(ipc_id, true);
          if (session_style.values.inline_preedit != inline_preedit)
            // in case of inline_preedit set in schema
            _UpdateInlinePreeditStatus(ipc_id);
          // refresh icon after schema changed
          _RefreshTrayIcon(session_id);
          m_ui->style() = style_data::render_style(session_style);
          const int timeout =
              engine::get_schema_timeout(m_state.presentation, m_state.policy);
          if (timeout) {
            ctx.aux.str = stat.schema_name;
            m_ui->Update(ctx, stat);
            m_ui->ShowWithTimeout(timeout);
          }
        }
      });
}
