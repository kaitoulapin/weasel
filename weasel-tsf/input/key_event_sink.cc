module;
#include "../com/globals.h"
#include <ipc/model.h>
#include <windows.h>
#include <msctf.h>
#include <wil/com.h>
#include "../diagnostics/composition_trace.h"
#include <ipc/key_event.h>

module weasel.tsf;
import weasel.tsf.key_translation;
import weasel.tsf.ipc_client;
import :service;
import :candidate;

import std;

static weasel::key_event prevKeyEvent;
static BOOL prevfEaten = FALSE;
static int keyCountToSimulate = 0;

void WeaselTSF::_ProcessKeyEvent(WPARAM wParam, LPARAM lParam, BOOL* pfEaten) {
  if (!IsActive()) {
    *pfEaten = FALSE;
    return;
  }
  // when _IsKeyboardDisabled don't eat the key,
  // when keyboard closable and keyboard closed, don't eat the key
  if ((_isToOpenClose && !_IsKeyboardOpen()) || _IsKeyboardDisabled()) {
    *pfEaten = FALSE;
    return;
  }

  const auto abandon_preedit = [&] {
    m_client.AbandonInput();
    TSF_TRACE("IpcInputAbandoned", TSF_OBJECT(this),
              TSF_VALUE(m_client.last_transport_error(), "error"));
    if (_status.composing || _IsComposing()) {
      _status.composing = false;
      _ResetPendingUI();
      _AbortComposition(true, false);
    }
    prevfEaten = FALSE;
    *pfEaten = FALSE;
  };
  // If the server is unavailable, pass keys through and retire stale UI.
  TSF_DIAGNOSTIC(const auto probe_start = ::GetTickCount64();)
  const bool connected = _EnsureServerConnected();
  TSF_TRACE("IpcSessionProbe", TSF_OBJECT(this),
            TSF_VALUE(::GetTickCount64() - probe_start, "elapsed_ms"),
            TSF_VALUE(m_client.last_transport_error(), "error"),
            TSF_VALUE(connected, "connected"));
  if (!connected) {
    abandon_preedit();
    return;
  }
  weasel::key_event ke;
  GetKeyboardState(key_dispatch_.keyboard_state().data());
  if (!weasel::convert_key_event(static_cast<UINT>(wParam),
                                 weasel::win32_key_message{lParam},
                                 key_dispatch_.keyboard_state(), ke)) {
    /* Unknown key event */
    *pfEaten = FALSE;
  } else {
    // cheet key code when vertical auto reverse happened, swap up and down
    if (_cand->GetIsReposition()) {
      if (ke.keycode == weasel::keysym_code(weasel::keysym::up))
        ke.keycode = weasel::keysym_code(weasel::keysym::down);
      else if (ke.keycode == weasel::keysym_code(weasel::keysym::down))
        ke.keycode = weasel::keysym_code(weasel::keysym::up);
    }
    if (!keyCountToSimulate) {
      TSF_DIAGNOSTIC(const auto key_start = ::GetTickCount64();)
      *pfEaten = (BOOL)m_client.ProcessKeyEvent(ke);
      TSF_TRACE("IpcKeyResult", TSF_OBJECT(this),
                TSF_VALUE(::GetTickCount64() - key_start, "elapsed_ms"),
                TSF_VALUE(m_client.last_transport_error(), "error"),
                TSF_VALUE(*pfEaten != FALSE, "consumed"),
                TSF_VALUE(m_client.has_session(), "has_session"));
      if (!m_client.has_session()) {
        abandon_preedit();
        return;
      }
    }

    if (ke.keycode == weasel::keysym_code(weasel::keysym::caps_lock)) {
      if (prevKeyEvent.keycode ==
              weasel::keysym_code(weasel::keysym::caps_lock) &&
          prevfEaten == TRUE &&
          (ke.mask & weasel::modifier_mask(weasel::key_modifier::release)) &&
          (!keyCountToSimulate)) {
        if ((GetKeyState(VK_CAPITAL) & 0x01)) {
          if (_committed || (!*pfEaten && _status.composing)) {
            keyCountToSimulate = 2;
            INPUT inputs[2];
            inputs[0].type = INPUT_KEYBOARD;
            inputs[0].ki = {VK_CAPITAL, 0, 0, 0, 0};
            inputs[1].type = INPUT_KEYBOARD;
            inputs[1].ki = {VK_CAPITAL, 0, KEYEVENTF_KEYUP, 0, 0};
            ::SendInput(sizeof(inputs) / sizeof(INPUT), inputs, sizeof(INPUT));
          }
        }
        *pfEaten = TRUE;
      }
      if (keyCountToSimulate)
        keyCountToSimulate--;
    }

    prevfEaten = *pfEaten;
    prevKeyEvent = ke;
  }
}

STDMETHODIMP WeaselTSF::OnSetFocus(BOOL fForeground) {
  TSF_TRACE("KeyboardFocus", TSF_OBJECT(this),
            TSF_VALUE(fForeground, "foreground"));
  if (!IsActive())
    return S_OK;
  if (fForeground)
    m_client.FocusIn();
  else {
    m_client.FocusOut();
    _AbortComposition();
  }

  return S_OK;
}

/* Some apps sends strange OnTestKeyDown/OnKeyDown combinations:
 *  Some sends OnKeyDown() only. (QQ2012)
 *  Some sends multiple OnTestKeyDown() for a single key event. (MS WORD 2010
 * x64)
 *
 * We assume every key event will eventually cause a OnKeyDown() call.
 * We use the key dispatch acknowledgement to omit multiple OnTestKeyDown()
 * calls, and for OnKeyDown() to check if the key has already been sent to the
 * server.
 */

STDMETHODIMP WeaselTSF::OnTestKeyDown(ITfContext* pContext,
                                      WPARAM wParam,
                                      LPARAM lParam,
                                      BOOL* pfEaten) {
  if (!IsActive()) {
    *pfEaten = FALSE;
    return S_OK;
  }
  if (key_dispatch_.skip_test_down()) {
    *pfEaten = TRUE;
    return S_OK;
  }
  _ProcessKeyEvent(wParam, lParam, pfEaten);
  _UpdateComposition(pContext);
  if (*pfEaten)
    key_dispatch_.acknowledge_down();
  return S_OK;
}

STDMETHODIMP WeaselTSF::OnKeyDown(ITfContext* pContext,
                                  WPARAM wParam,
                                  LPARAM lParam,
                                  BOOL* pfEaten) {
  if (!IsActive()) {
    *pfEaten = FALSE;
    return S_OK;
  }
  if (key_dispatch_.consume_down()) {
    *pfEaten = TRUE;
  } else {
    _ProcessKeyEvent(wParam, lParam, pfEaten);
    _UpdateComposition(pContext);
  }
  return S_OK;
}

STDMETHODIMP WeaselTSF::OnTestKeyUp(ITfContext* pContext,
                                    WPARAM wParam,
                                    LPARAM lParam,
                                    BOOL* pfEaten) {
  if (!IsActive()) {
    *pfEaten = FALSE;
    return S_OK;
  }
  if (key_dispatch_.skip_test_up()) {
    *pfEaten = TRUE;
    return S_OK;
  }
  _ProcessKeyEvent(wParam, lParam, pfEaten);
  _UpdateComposition(pContext);
  if (*pfEaten)
    key_dispatch_.acknowledge_up();
  return S_OK;
}

STDMETHODIMP WeaselTSF::OnKeyUp(ITfContext* pContext,
                                WPARAM wParam,
                                LPARAM lParam,
                                BOOL* pfEaten) {
  if (!IsActive()) {
    *pfEaten = FALSE;
    return S_OK;
  }
  if (key_dispatch_.consume_up()) {
    *pfEaten = TRUE;
  } else {
    _ProcessKeyEvent(wParam, lParam, pfEaten);
    if (!_async_edit)
      _UpdateComposition(pContext);
  }
  return S_OK;
}

STDMETHODIMP WeaselTSF::OnPreservedKey(ITfContext* pContext,
                                       REFGUID rguid,
                                       BOOL* pfEaten) {
  *pfEaten = FALSE;
  return S_OK;
}

BOOL WeaselTSF::_InitKeyEventSink() {
  wil::com_ptr_nothrow<ITfKeystrokeMgr> manager;
  if (_pThreadMgr->QueryInterface(manager.put()) != S_OK)
    return FALSE;
  const auto client = _tfClientId;
  if (manager->AdviseKeyEventSink(client, static_cast<ITfKeyEventSink*>(this),
                                  TRUE) != S_OK)
    return FALSE;
  if (!IsActive()) {
    manager->UnadviseKeyEventSink(client);
    return FALSE;
  }
  _keySinkClientId = client;
  _keySinkManager = std::move(manager);
  return TRUE;
}

void WeaselTSF::_UninitKeyEventSink() {
  auto manager = std::move(_keySinkManager);
  const auto client = std::exchange(_keySinkClientId, TF_CLIENTID_NULL);
  if (manager)
    manager->UnadviseKeyEventSink(client);
}
