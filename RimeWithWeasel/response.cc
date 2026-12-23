#include "stdafx.h"
#include <RimeWithWeasel.h>
#include <weasel_engine_snapshot.h>
#include <weasel_engine_response.h>

import weasel.text;

using namespace weasel;

bool RimeWithWeaselHandler::_Respond(WeaselSessionId ipc_id, EatLine eat) {
  WeaselResponseView view{};
  std::wstring commit_text, schema, preedit, suffix, candidates, style;
  const auto& session_style = get_session_style(ipc_id);
  const auto session_id = to_session_id(ipc_id);

  engine::WithCommit(m_engine.get(), session_id,
                     [&](const WeaselCommitView& commit) {
                       commit_text = u8tow(commit.text ? commit.text : "");
                       view.commit = engine::WideText(commit_text);
                     });

  bool is_composing = false;
  engine::WithStatus(
      m_engine.get(), session_id, [&](const WeaselStatusView& status) {
        is_composing = !!status.composing;
        schema = u8tow(status.schema_id ? status.schema_id : "");
        view.schema = engine::WideText(schema);
        view.status_flags =
            (!!status.ascii_mode ? 1u : 0u) | (is_composing ? 2u : 0u) |
            (!!status.disabled ? 4u : 0u) | (!!status.full_shape ? 8u : 0u);
        weasel_sessions_observe_ascii(m_sessions.get(), m_engine.get(), ipc_id,
                                      status.ascii_mode);
      });

  engine::WithContext(
      m_engine.get(), session_id, [&](const WeaselContextView& ctx) {
        const bool has_candidates = ctx.num_candidates > 0;
        CandidateInfo cinfo;
        if (has_candidates)
          _GetCandidateInfo(cinfo, ctx);
        if (is_composing) {
          view.context_action = true;
          const char* text = ctx.preedit ? ctx.preedit : "";
          const auto composition = [&] {
            preedit = u8tow(text);
            view.preedit = engine::WideText(preedit);
            if (ctx.sel_start <= ctx.sel_end) {
              view.cursor_present = true;
              view.cursor[0] = utf8towcslen(text, ctx.sel_start);
              view.cursor[1] = utf8towcslen(text, ctx.sel_end);
              view.cursor[2] = utf8towcslen(text, ctx.cursor_pos);
            }
          };
          switch (session_style.preedit_type) {
            case UIStyle::PREVIEW:
              if (ctx.commit_preview) {
                const char* first = ctx.commit_preview;
                preedit = u8tow(first);
                view.preedit = engine::WideText(preedit);
                view.cursor_present = true;
                view.cursor[0] = utf8towcslen(first, 0);
                view.cursor[1] = view.cursor[2] =
                    utf8towcslen(first, static_cast<int>(std::strlen(first)));
                break;
              }
              [[fallthrough]];
            case UIStyle::COMPOSITION:
              composition();
              break;
            case UIStyle::PREVIEW_ALL: {
              composition();
              // Keep Windows' native printf label formatting and the existing
              // escaped CandidateInfo payload until the archive is replaced.
              suffix = L"  [";
              const bool label_valid = session_style.label_font_point > 0;
              const bool comment_valid = session_style.comment_font_point > 0;
              const std::wstring mark = session_style.mark_text.empty()
                                            ? L"*"
                                            : session_style.mark_text;
              for (size_t i = 0; i < ctx.num_candidates; ++i) {
                std::wstring label;
                if (label_valid) {
                  wchar_t buffer[128];
                  swprintf_s<128>(buffer,
                                  session_style.label_text_format.c_str(),
                                  cinfo.labels.at(i).str.c_str());
                  label = buffer;
                }
                suffix.append(L" ");
                if (i == static_cast<size_t>(ctx.highlighted))
                  suffix.append(mark);
                suffix.append(escape_string(label))
                    .append(cinfo.candies.at(i).str)
                    .append(L" ");
                if (comment_valid)
                  suffix.append(escape_string(cinfo.comments.at(i).str));
              }
              suffix.append(L" ]");
              view.suffix = engine::WideText(suffix);
              break;
            }
          }
        }
        if (has_candidates) {
          std::wstringstream stream;
          boost::archive::text_woarchive archive(stream);
          archive << cinfo;
          candidates = stream.str();
          view.candidates = engine::WideText(candidates);
        }
      });

  view.inline_preedit = session_style.inline_preedit;
  view.reserve_mark_space = session_style.reserve_mark_space;
  if (!weasel_sessions_synced(m_sessions.get(), ipc_id)) {
    std::wstringstream stream;
    boost::archive::text_woarchive archive(stream);
    archive << session_style;
    style = stream.str();
    view.style = engine::WideText(style);
    weasel_sessions_set_synced(m_sessions.get(), ipc_id, true);
  }

  std::wstring header, body;
  return engine::EncodeResponse(view, header, body) && eat(header) && eat(body);
}
