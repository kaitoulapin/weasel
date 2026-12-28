#include "Deserializer.h"
#include "Configurator.h"

import std;

using namespace weasel;

Deserializer::Ptr Configurator::Create(ResponseParser* pTarget) {
  return Deserializer::Ptr(new Configurator(pTarget));
}

Configurator::Configurator(ResponseParser* pTarget) : Deserializer(pTarget) {}

Configurator::~Configurator() {}

void Configurator::Store(Deserializer::KeyType const& key,
                         std::wstring const& value) {
  if (key.size() < 2)
    return;
  if (key[1] == L"reserve_mark_space") {
    if (m_pTarget->p_style && (value == L"0" || value == L"1"))
      m_pTarget->p_style->reserve_mark_space = (value == L"1");
    return;
  }
  // inline_preedit is sent first on every response, including by old servers
  // that do not send reserve_mark_space. Missing extensions keep the default.
  if (key[1] == L"inline_preedit" && m_pTarget->p_style) {
    m_pTarget->p_style->reserve_mark_space = false;
    m_pTarget->p_style->independent_render_mode = 0;
  }
  if (key[1] == L"independent_render_mode") {
    if (m_pTarget->p_style && value.size() == 1 && value[0] >= L'1' &&
        value[0] <= L'9')
      m_pTarget->p_style->independent_render_mode =
          static_cast<unsigned char>(value[0] - L'0');
    else if (m_pTarget->p_style && value == L"10")
      m_pTarget->p_style->independent_render_mode = 10;
    else if (m_pTarget->p_style && value.size() == 2 && value[0] >= L'1' &&
             value[0] <= L'2' && value[1] >= L'0' && value[1] <= L'9') {
      const int mode = (value[0] - L'0') * 10 + value[1] - L'0';
      if (mode >= 17 && mode <= 26)
        m_pTarget->p_style->independent_render_mode =
            static_cast<unsigned char>(mode);
    }
    return;
  }
  if (!m_pTarget->p_context || !m_pTarget->p_config)
    return;
  bool bool_value = (!value.empty() && value != L"0");
  if (key[1] == L"inline_preedit") {
    m_pTarget->p_config->inline_preedit = bool_value;
    m_pTarget->p_config->discard_preedit_on_external_termination = false;
  } else if (key[1] == L"discard_preedit_on_external_termination") {
    m_pTarget->p_config->discard_preedit_on_external_termination =
        (value == L"1");
  }
}
