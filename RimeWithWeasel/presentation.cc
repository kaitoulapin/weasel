#include "stdafx.h"
#include <RimeWithWeasel.h>
#include <weasel_engine_snapshot.h>
#include <WeaselUtility.h>

import weasel.text;

using namespace weasel;

void RimeWithWeaselHandler::_GetCandidateInfo(CandidateInfo& cinfo,
                                              const WeaselContextView& ctx) {
  cinfo.candies.resize(ctx.num_candidates);
  cinfo.comments.resize(ctx.num_candidates);
  cinfo.labels.resize(ctx.num_candidates);
  for (size_t i = 0; i < ctx.num_candidates; ++i) {
    WeaselCandidateView candidate{};
    if (!weasel_engine_candidate_at(&ctx, i, &candidate))
      continue;
    cinfo.candies[i].str =
        escape_string(u8tow(candidate.text ? candidate.text : ""));
    if (candidate.comment)
      cinfo.comments[i].str = escape_string(u8tow(candidate.comment));
    cinfo.labels[i].str =
        candidate.label ? escape_string(u8tow(candidate.label))
                        : escape_string(std::wstring(
                              1, static_cast<wchar_t>(candidate.label_unit)));
  }
  cinfo.highlighted = ctx.highlighted;
  cinfo.currentPage = ctx.page_no;
  cinfo.is_last_page = ctx.is_last_page;
}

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
  std::string message_type, message_value, message_label, option_name;
  if (!engine::WithNotification(
          m_engine.get(),
          [&](const WeaselNotificationView& notification) {
            message_type = notification.kind;
            message_value = notification.value;
            message_label = notification.label;
            option_name = notification.option_name;
          }) ||
      message_type.empty() || message_value.empty())
    return m_ui->IsCountingDown();
  // show as auxiliary string
  std::wstring& tips(ctx.aux.str);
  bool show_icon = false;
  if (message_type == "deploy") {
    if (message_value == "start")
      tips = m_deploy_start;
    else if (message_value == "success")
      tips = m_deploy_success;
    else if (message_value == "failure")
      tips = m_deploy_failure;
  } else if (message_type == "schema") {
    tips = /*L"【" + */ status.schema_name /* + L"】"*/;
  } else if (message_type == "option") {
    status.type = SCHEMA;
    if (message_value == "!ascii_mode") {
      show_icon = true;
    } else if (message_value == "ascii_mode") {
      show_icon = true;
    } else
      tips = u8tow(message_label);

    if (message_value == "full_shape" || message_value == "!full_shape")
      status.type = FULL_SHAPE;
  }
  auto counter = m_ui->IsCountingDown();
  if (!show_icon && counter)
    return counter;
  auto foption = m_show_notifications.find(option_name);
  auto falways = m_show_notifications.find("always");
  if ((!m_adding_session && (foption != m_show_notifications.end() ||
                             falways != m_show_notifications.end())) ||
      message_type == "deploy") {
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
            if (m_show_notifications.find("schema") !=
                    m_show_notifications.end() &&
                m_show_notifications_time > 0) {
              ctx.aux.str = stat.schema_name;
              m_ui->Update(ctx, stat);
              m_ui->ShowWithTimeout(m_show_notifications_time);
            }
          }
        }
      });
}

void RimeWithWeaselHandler::_GetContext(Context& weasel_context,
                                        RimeSessionId session_id) {
  engine::WithContext(
      m_engine.get(), session_id, [&](const WeaselContextView& ctx) {
        if (ctx.length > 0) {
          weasel_context.preedit.str = u8tow(ctx.preedit ? ctx.preedit : "");
          if (ctx.sel_start < ctx.sel_end) {
            TextAttribute attr;
            attr.type = HIGHLIGHTED;
            attr.range.start =
                utf8towcslen(ctx.preedit ? ctx.preedit : "", ctx.sel_start);
            attr.range.end =
                utf8towcslen(ctx.preedit ? ctx.preedit : "", ctx.sel_end);

            weasel_context.preedit.attributes.push_back(attr);
          }
        }
        if (ctx.num_candidates) {
          CandidateInfo& cinfo(weasel_context.cinfo);
          _GetCandidateInfo(cinfo, ctx);
        }
      });
}
