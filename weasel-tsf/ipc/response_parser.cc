module;
#include <windows.h>
#include <ipc/model.h>

module weasel.tsf.response_parser;

import std;
import weasel.text;

using namespace weasel;

response_parser::response_parser(std::wstring* commit,
                                 ipc_context* context,
                                 ipc_status* status,
                                 ipc_config* config,
                                 ui_style* style) noexcept
    : commit_(commit),
      context_(context),
      status_(status),
      config_(config),
      style_(style) {}

bool response_parser::operator()(LPWSTR buffer, UINT length) {
  archive_valid_ = true;
  std::wispanstream bs(std::span{buffer, length});
  std::wstring line;
  while (bs.good()) {
    std::getline(bs, line);
    if (!bs.good())
      return false;
    if (line == L".")
      break;
    feed(line);
    if (!archive_valid_)
      return false;
  }
  return bs.good();
}

response_parser::action response_parser::classify(
    std::wstring_view name) noexcept {
  if (name == L"action")
    return action::activate;
  if (name == L"commit")
    return action::commit;
  if (name == L"ctx")
    return action::context;
  if (name == L"status")
    return action::status;
  if (name == L"config")
    return action::config;
  if (name == L"style")
    return action::style;
  return action::unknown;
}

void response_parser::feed(const std::wstring& line) {
  if (line.empty() || line.front() == L'#')
    return;
  const auto separator = line.find_first_of(L'=');
  if (separator == std::wstring::npos)
    return;

  key_parts key;
  split(key, line.substr(0, separator), L".");
  if (key.empty())
    return;
  const auto kind = classify(key.front());
  if ((enabled_ & std::to_underlying(kind)) == 0)
    return;
  const auto value = line.substr(separator + 1);
  switch (kind) {
    case action::activate:
      store_action(key, value);
      break;
    case action::commit:
      store_commit(key, value);
      break;
    case action::context:
      store_context(key, value);
      break;
    case action::status:
      store_status(key, value);
      break;
    case action::config:
      store_config(key, value);
      break;
    case action::style:
      store_style(value);
      break;
    case action::unknown:
      break;
  }
}

void response_parser::store_action(const key_parts& key,
                                   const std::wstring& value) {
  if (key.size() != 1)
    return;
  key_parts actions;
  split(actions, value, L",");
  for (const auto& name : actions)
    enabled_ |= std::to_underlying(classify(name));
}

void response_parser::store_commit(const key_parts& key,
                                   const std::wstring& value) {
  if (commit_ && key.size() == 1)
    *commit_ = unescape_string(value);
}
