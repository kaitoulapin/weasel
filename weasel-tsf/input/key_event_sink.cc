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

void tsf_service::process_key_event(WPARAM wParam,
                                    LPARAM lParam,
                                    BOOL* pfEaten) {
  if (!is_active()) {
    *pfEaten = FALSE;
    return;
  }
  // when _IsKeyboardDisabled don't eat the key,
  // when keyboard closable and keyboard closed, don't eat the key
  if ((keyboard_open_close_enabled_ && !is_keyboard_open()) ||
      is_keyboard_disabled()) {
    *pfEaten = FALSE;
    return;
  }

  const auto abandon_preedit = [&] {
    client_.abandon_input();
    TSF_TRACE("IpcInputAbandoned", TSF_OBJECT(this),
              TSF_VALUE(client_.last_transport_error(), "error"));
    if (status_.composing || is_composing()) {
      status_.composing = false;
      reset_pending_ui();
      abort_composition(true, false);
    }
    prevfEaten = FALSE;
    *pfEaten = FALSE;
  };
  // If the server is unavailable, pass keys through and retire stale UI.
  TSF_DIAGNOSTIC(const auto probe_start = ::GetTickCount64();)
  const bool connected = ensure_server_connected();
  TSF_TRACE("IpcSessionProbe", TSF_OBJECT(this),
            TSF_VALUE(::GetTickCount64() - probe_start, "elapsed_ms"),
            TSF_VALUE(client_.last_transport_error(), "error"),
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
    if (candidate_list_->GetIsReposition()) {
      if (ke.keycode == weasel::keysym_code(weasel::keysym::up))
        ke.keycode = weasel::keysym_code(weasel::keysym::down);
      else if (ke.keycode == weasel::keysym_code(weasel::keysym::down))
        ke.keycode = weasel::keysym_code(weasel::keysym::up);
    }
    if (!keyCountToSimulate) {
      TSF_DIAGNOSTIC(const auto key_start = ::GetTickCount64();)
      *pfEaten = (BOOL)client_.process_key_event(ke);
      TSF_TRACE("IpcKeyResult", TSF_OBJECT(this),
                TSF_VALUE(::GetTickCount64() - key_start, "elapsed_ms"),
                TSF_VALUE(client_.last_transport_error(), "error"),
                TSF_VALUE(*pfEaten != FALSE, "consumed"),
                TSF_VALUE(client_.has_session(), "has_session"));
      if (!client_.has_session()) {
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
          if (committed_ || (!*pfEaten && status_.composing)) {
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

STDMETHODIMP tsf_service::OnSetFocus(BOOL fForeground) {
  TSF_TRACE("KeyboardFocus", TSF_OBJECT(this),
            TSF_VALUE(fForeground, "foreground"));
  if (!is_active())
    return S_OK;
  if (fForeground)
    client_.focus_in();
  else {
    client_.focus_out();
    abort_composition();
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

STDMETHODIMP tsf_service::OnTestKeyDown(ITfContext* pContext,
                                        WPARAM wParam,
                                        LPARAM lParam,
                                        BOOL* pfEaten) {
  if (!is_active()) {
    *pfEaten = FALSE;
    return S_OK;
  }
  if (key_dispatch_.skip_test_down()) {
    *pfEaten = TRUE;
    return S_OK;
  }
  process_key_event(wParam, lParam, pfEaten);
  update_composition(pContext);
  if (*pfEaten)
    key_dispatch_.acknowledge_down();
  return S_OK;
}

STDMETHODIMP tsf_service::OnKeyDown(ITfContext* pContext,
                                    WPARAM wParam,
                                    LPARAM lParam,
                                    BOOL* pfEaten) {
  if (!is_active()) {
    *pfEaten = FALSE;
    return S_OK;
  }
  if (key_dispatch_.consume_down()) {
    *pfEaten = TRUE;
  } else {
    process_key_event(wParam, lParam, pfEaten);
    update_composition(pContext);
  }
  return S_OK;
}

STDMETHODIMP tsf_service::OnTestKeyUp(ITfContext* pContext,
                                      WPARAM wParam,
                                      LPARAM lParam,
                                      BOOL* pfEaten) {
  if (!is_active()) {
    *pfEaten = FALSE;
    return S_OK;
  }
  if (key_dispatch_.skip_test_up()) {
    *pfEaten = TRUE;
    return S_OK;
  }
  process_key_event(wParam, lParam, pfEaten);
  update_composition(pContext);
  if (*pfEaten)
    key_dispatch_.acknowledge_up();
  return S_OK;
}

STDMETHODIMP tsf_service::OnKeyUp(ITfContext* pContext,
                                  WPARAM wParam,
                                  LPARAM lParam,
                                  BOOL* pfEaten) {
  if (!is_active()) {
    *pfEaten = FALSE;
    return S_OK;
  }
  if (key_dispatch_.consume_up()) {
    *pfEaten = TRUE;
  } else {
    process_key_event(wParam, lParam, pfEaten);
    if (!async_edit_)
      update_composition(pContext);
  }
  return S_OK;
}

STDMETHODIMP tsf_service::OnPreservedKey(ITfContext* pContext,
                                         REFGUID rguid,
                                         BOOL* pfEaten) {
  *pfEaten = FALSE;
  return S_OK;
}

BOOL tsf_service::init_key_event_sink() {
  wil::com_ptr_nothrow<ITfKeystrokeMgr> manager;
  if (thread_mgr_->QueryInterface(manager.put()) != S_OK)
    return FALSE;
  const auto client = client_id_;
  if (manager->AdviseKeyEventSink(client, static_cast<ITfKeyEventSink*>(this),
                                  TRUE) != S_OK)
    return FALSE;
  if (!is_active()) {
    manager->UnadviseKeyEventSink(client);
    return FALSE;
  }
  key_sink_client_id_ = client;
  key_sink_manager_ = std::move(manager);
  return TRUE;
}

void tsf_service::uninit_key_event_sink() {
  auto manager = std::move(key_sink_manager_);
  const auto client = std::exchange(key_sink_client_id_, TF_CLIENTID_NULL);
  if (manager)
    manager->UnadviseKeyEventSink(client);
}
