module weasel.tsf.response_parser;

import std;

using namespace weasel;

void response_parser::store_config(const key_parts& key,
                                   std::wstring const& value) {
  if (key.size() < 2)
    return;
  const auto& field = key.at(1);
  if (field == L"reserve_mark_space") {
    if (style_ && (value == L"0" || value == L"1"))
      style_->reserve_mark_space = (value == L"1");
    return;
  }
  // inline_preedit is sent first on every response, including by old servers
  // that do not send reserve_mark_space. Missing extensions keep the default.
  if (field == L"inline_preedit" && style_) {
    style_->reserve_mark_space = false;
    style_->independent_render_mode = 0;
  }
  if (field == L"independent_render_mode") {
    constexpr int decimal_radix = 10;
    constexpr unsigned char last_independent_mode = 10;
    constexpr int first_owned_mode = 17;
    constexpr int last_owned_mode = 26;
    if (style_ && value.size() == 1 && value.front() >= L'1' &&
        value.front() <= L'9')
      style_->independent_render_mode =
          static_cast<unsigned char>(value.front() - L'0');
    else if (style_ && value == L"10")
      style_->independent_render_mode = last_independent_mode;
    else if (style_ && value.size() == 2 && value.front() >= L'1' &&
             value.front() <= L'2' && value.back() >= L'0' &&
             value.back() <= L'9') {
      const auto mode =
          (value.front() - L'0') * decimal_radix + value.back() - L'0';
      if (mode >= first_owned_mode && mode <= last_owned_mode)
        style_->independent_render_mode = static_cast<unsigned char>(mode);
    }
    return;
  }
  if (!context_ || !config_)
    return;
  const bool bool_value = (!value.empty() && value != L"0");
  if (field == L"inline_preedit") {
    config_->inline_preedit = bool_value;
    config_->discard_preedit_on_external_termination = false;
  } else if (field == L"discard_preedit_on_external_termination") {
    config_->discard_preedit_on_external_termination = (value == L"1");
  }
}
