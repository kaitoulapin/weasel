#include "stdafx.h"
#include <RimeWithWeasel.h>
#include <weasel_engine_snapshot.h>
#include <WeaselUtility.h>
#include <vector>

import weasel.text;

using namespace weasel;

bool RimeWithWeaselHandler::_Respond(WeaselSessionId ipc_id, EatLine eat) {
  std::wstring body;
  body.reserve(4096);
  std::vector<const char*> actions;
  actions.reserve(8);

  auto& session_style = get_session_style(ipc_id);
  RimeSessionId session_id = to_session_id(ipc_id);
  engine::WithCommit(
      m_engine.get(), session_id, [&](const WeaselCommitView& commit) {
        actions.push_back("commit");
        std::wstring commit_text_w =
            escape_string(u8tow(commit.text ? commit.text : ""));
        body.append(L"commit=").append(commit_text_w).append(L"\n");
      });

  bool is_composing = false;
  static const std::wstring Bool_wstring[] = {L"0", L"1"};
  engine::WithStatus(
      m_engine.get(), session_id, [&](const WeaselStatusView& status) {
        is_composing = !!status.composing;
        actions.push_back("status");
        body.append(L"status.ascii_mode=")
            .append(Bool_wstring[!!status.ascii_mode])
            .append(L"\n")
            .append(L"status.composing=")
            .append(Bool_wstring[!!status.composing])
            .append(L"\n")
            .append(L"status.disabled=")
            .append(Bool_wstring[!!status.disabled])
            .append(L"\n")
            .append(L"status.full_shape=")
            .append(Bool_wstring[!!status.full_shape])
            .append(L"\n")
            .append(L"status.schema_id=")
            .append(status.schema_id ? u8tow(status.schema_id) : std::wstring())
            .append(L"\n");
        weasel_sessions_observe_ascii(m_sessions.get(), m_engine.get(), ipc_id,
                                      status.ascii_mode);
      });

  engine::WithContext(
      m_engine.get(), session_id, [&](const WeaselContextView& ctx) {
        bool has_candidates = ctx.num_candidates > 0;
        CandidateInfo cinfo;
        if (has_candidates) {
          _GetCandidateInfo(cinfo, ctx);
        }
        if (is_composing) {
          const char* preedit = ctx.preedit ? ctx.preedit : "";
          const auto& start = ctx.sel_start;
          const auto& end = ctx.sel_end;
          const auto& cursor = ctx.cursor_pos;
          static const auto u8towstring = [](const char* u8str, int len = 0) {
            return std::to_wstring(utf8towcslen(u8str, len));
          };
          actions.push_back("ctx");
          switch (session_style.preedit_type) {
            case UIStyle::PREVIEW: {
              if (ctx.commit_preview) {
                const char* first_utf8 = ctx.commit_preview;
                const size_t first_len = std::strlen(first_utf8);
                const std::wstring first_w = escape_string(u8tow(first_utf8));
                const std::wstring tmp =
                    u8towstring(first_utf8, (int)first_len);
                body.append(L"ctx.preedit=")
                    .append(first_w)
                    .append(L"\n")
                    .append(L"ctx.preedit.cursor=")
                    .append(u8towstring(first_utf8, 0))
                    .append(L",")
                    .append(tmp)
                    .append(L",")
                    .append(tmp)
                    .append(L"\n");
                break;
              }
              // no preview, fall back to composition
            }
            case UIStyle::COMPOSITION: {
              body.append(L"ctx.preedit=")
                  .append(escape_string(u8tow(preedit)))
                  .append(L"\n");
              if (start <= end) {
                body.append(L"ctx.preedit.cursor=")
                    .append(u8towstring(preedit, start))
                    .append(L",")
                    .append(u8towstring(preedit, end))
                    .append(L",")
                    .append(u8towstring(preedit, cursor))
                    .append(L"\n");
              }
              break;
            }
            case UIStyle::PREVIEW_ALL: {
              body.append(L"ctx.preedit=")
                  .append(escape_string(u8tow(preedit)))
                  .append(L"  [");
              auto label_valid = session_style.label_font_point > 0;
              auto comment_valid = session_style.comment_font_point > 0;
              const std::wstring mark_text_w = session_style.mark_text.empty()
                                                   ? std::wstring(L"*")
                                                   : session_style.mark_text;
              for (size_t i = 0; i < ctx.num_candidates; i++) {
                std::wstring label_w;
                if (label_valid) {
                  wchar_t buf_lbl[128];
                  swprintf_s<128>(buf_lbl,
                                  session_style.label_text_format.c_str(),
                                  cinfo.labels.at(i).str.c_str());
                  label_w = std::wstring(buf_lbl);
                }
                std::wstring comment_w =
                    comment_valid ? cinfo.comments.at(i).str : std::wstring();
                std::wstring prefix_w =
                    (i != static_cast<size_t>(ctx.highlighted)) ? std::wstring()
                                                                : mark_text_w;
                body.append(L" ")
                    .append(prefix_w)
                    .append(escape_string(label_w))
                    .append(cinfo.candies.at(i).str)
                    .append(L" ")
                    .append(escape_string(comment_w));
              }
              body.append(L" ]\n");
              if (start <= end) {
                body.append(L"ctx.preedit.cursor=")
                    .append(u8towstring(preedit, start))
                    .append(L",")
                    .append(u8towstring(preedit, end))
                    .append(L",")
                    .append(u8towstring(preedit, cursor))
                    .append(L"\n");
              }
              break;
            }
          }
        }
        if (has_candidates) {
          std::wstringstream ss;
          boost::archive::text_woarchive oa(ss);

          oa << cinfo;

          auto s = ss.str();
          body.append(L"ctx.cand=").append(std::move(s)).append(L"\n");
        }
      });

  // configuration information
  actions.push_back("config");
  body.append(L"config.inline_preedit=")
      .append(std::to_wstring((int)session_style.inline_preedit))
      .append(L"\n");
  body.append(L"config.reserve_mark_space=")
      .append(session_style.reserve_mark_space ? L"1\n" : L"0\n");

  // style
  if (!weasel_sessions_synced(m_sessions.get(), ipc_id)) {
    std::wstringstream ss;
    boost::archive::text_woarchive oa(ss);
    oa << session_style;

    actions.push_back("style");
    body.append(L"style=").append(ss.str()).append(L"\n");
    weasel_sessions_set_synced(m_sessions.get(), ipc_id, true);
  }

  // summarize: send header first to avoid vector head-insert cost
  std::wstring header;
  if (actions.empty()) {
    header = L"action=noop\n";
  } else {
    std::string actionList;
    actionList.reserve(64);
    for (size_t i = 0; i < actions.size(); ++i) {
      if (i > 0)
        actionList += ',';
      actionList += actions[i];
    }
    header = std::wstring(L"action=") + u8tow(actionList) + L"\n";
  }
  if (!eat(header))
    return false;

  body.append(L".\n");
  if (!eat(body))
    return false;

  return true;
}
