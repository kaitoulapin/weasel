#include "stdafx.h"
#include "Deserializer.h"
#include "Styler.h"
#include <weasel_archive.h>

using namespace weasel;

Styler::Styler(weasel::ResponseParser* pTarget) : Deserializer(pTarget) {}

Styler::~Styler() {}

void Styler::Store(weasel::Deserializer::KeyType const& key,
                   std::wstring const& value) {
  if (!m_pTarget->p_style)
    return;

  if (!archive::DecodeStyle(value, *m_pTarget->p_style))
    m_pTarget->RejectArchive();
}

weasel::Deserializer::Ptr Styler::Create(weasel::ResponseParser* pTarget) {
  return Deserializer::Ptr(new Styler(pTarget));
}
