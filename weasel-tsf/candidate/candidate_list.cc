module;
#include "../com/globals.h"
#include <ipc/model.h>
#include <windows.h>
#include <msctf.h>
#include <ctffunc.h>
#include <wil/com.h>
#include <cassert>
#include <oleauto.h>
#include "../diagnostics/composition_trace.h"
#include <ipc/key_event.h>
#include <math.h>
#include <wil/resource.h>

module weasel.tsf;
import weasel.tsf.key_translation;
import weasel.tsf.ui;
import weasel.tsf.ipc_client;
import :service;
import :candidate;

import std;
import weasel.localization;

using namespace std;
using namespace weasel;

tsf_candidate_list::tsf_candidate_list(tsf_service* text_service)
    : ui_(std::make_unique<candidate_ui>()),
      owner_(text_service),
      localized_description_(
          native_text(native_ui_language(), native_message::candidate_list)) {}

tsf_candidate_list::~tsf_candidate_list() = default;

STDMETHODIMP tsf_candidate_list::QueryInterface(REFIID riid, void** ppv_obj) {
  if (ppv_obj == nullptr) {
    return E_INVALIDARG;
  }

  *ppv_obj = nullptr;

  if (IsEqualIID(riid, IID_ITfUIElement) ||
      IsEqualIID(riid, IID_ITfCandidateListUIElement) ||
      IsEqualIID(riid, IID_ITfCandidateListUIElementBehavior)) {
    *ppv_obj = static_cast<ITfCandidateListUIElementBehavior*>(this);
  } else if (IsEqualIID(riid, IID_IUnknown) ||
             IsEqualIID(riid,
                        __uuidof(ITfIntegratableCandidateListUIElement))) {
    *ppv_obj = static_cast<ITfIntegratableCandidateListUIElement*>(this);
  }

  if (*ppv_obj) {
    AddRef();
    return S_OK;
  }

  return E_NOINTERFACE;
}

STDMETHODIMP_(ULONG) tsf_candidate_list::AddRef(void) {
  return ++ref_count_;
}

STDMETHODIMP_(ULONG) tsf_candidate_list::Release(void) {
  assert(ref_count_ > 0);
  const auto cr = --ref_count_;

  if (cr == 0) {
    delete this;
  }

  return cr;
}

STDMETHODIMP tsf_candidate_list::GetDescription(BSTR* pbstr) {
  if (!pbstr)
    return E_INVALIDARG;
  // The COM caller owns the BSTR. Only the source string is shared.
  *pbstr = SysAllocString(localized_description_);
  return *pbstr ? S_OK : E_OUTOFMEMORY;
}

STDMETHODIMP tsf_candidate_list::GetGUID(GUID* pguid) {
  // Stable TSF candidate UI element identifier (not numeric parameters).
  constexpr GUID candidate_ui_guid{
      0x36c3c795,
      0x7159,
      0x45aa,
      {0xab, 0x12, 0x30, 0x22, 0x9a, 0x51, 0xdb, 0xd3}};
  *pguid = candidate_ui_guid;
  return S_OK;
}

#ifdef WEASEL_TSF_DIAGNOSTICS
namespace {
void trace_candidate_bounds(tsf_service* tsf,
                            weasel::candidate_ui& ui,
                            const char* phase) {
  if (!tsf_trace_enabled())
    return;
  const auto hwnd = ui.hwnd();
  RECT bounds{};
  const BOOL valid = hwnd && GetWindowRect(hwnd, &bounds);
  TSF_TRACE(
      "CandidateBounds", TSF_OBJECT(tsf), TraceLoggingPointer(hwnd, "hwnd"),
      TraceLoggingString(phase, "phase"),
      TSF_VALUE(tsf ? tsf->candidate_position_revision() : 0, "revision"),
      TSF_VALUE(valid, "valid"),
      TSF_VALUE(hwnd && IsWindowVisible(hwnd), "visible"), TSF_RECT(bounds));
}
}  // namespace
#endif

STDMETHODIMP tsf_candidate_list::Show(BOOL show_candidate_window) {
  TSF_TRACE("CandidateShow", TSF_OBJECT(owner_),
            TSF_VALUE(show_candidate_window, "show"));
  if (show_candidate_window && owner_)
    ui_->show();
  else
    ui_->hide();
  TSF_DIAGNOSTIC(trace_candidate_bounds(owner_, *ui_, "show");)
  return S_OK;
}

STDMETHODIMP tsf_candidate_list::IsShown(BOOL* is_shown) {
  *is_shown = ui_->is_shown();
  return S_OK;
}

STDMETHODIMP tsf_candidate_list::GetUpdatedFlags(DWORD* flags) {
  if (!flags)
    return E_INVALIDARG;

  *flags = TF_CLUIE_DOCUMENTMGR | TF_CLUIE_COUNT | TF_CLUIE_SELECTION |
           TF_CLUIE_STRING | TF_CLUIE_CURRENTPAGE;
  return S_OK;
}

STDMETHODIMP tsf_candidate_list::GetDocumentMgr(ITfDocumentMgr** ppdim) {
  if (!ppdim)
    return E_POINTER;
  *ppdim = nullptr;
  auto thread_manager = owner_ ? owner_->get_thread_mgr() : nullptr;
  if (thread_manager == nullptr) {
    return E_FAIL;
  }
  if (FAILED(thread_manager->GetFocus(ppdim)) || (*ppdim == nullptr)) {
    return E_FAIL;
  }
  return S_OK;
}

STDMETHODIMP tsf_candidate_list::GetCount(UINT* candidate_count) {
  *candidate_count = static_cast<UINT>(ui_->ctx().cinfo.candies.size());
  return S_OK;
}

STDMETHODIMP tsf_candidate_list::GetSelection(UINT* selected_candidate_index) {
  *selected_candidate_index = ui_->ctx().cinfo.highlighted;
  return S_OK;
}

STDMETHODIMP tsf_candidate_list::GetString(UINT index, BSTR* pbstr) {
  *pbstr = nullptr;
  auto& cinfo = ui_->ctx().cinfo;
  if (index >= cinfo.candies.size())
    return E_INVALIDARG;

  const auto& str = cinfo.candies.at(index).str;
  *pbstr = SysAllocStringLen(str.c_str(), static_cast<UINT>(str.size()) + 1);

  return S_OK;
}

STDMETHODIMP tsf_candidate_list::GetPageIndex(UINT* page_index,
                                              UINT size,
                                              UINT* page_count) {
  if (!page_count)
    return E_INVALIDARG;
  *page_count = 1;
  if (page_index) {
    if (size < *page_count) {
      return E_INVALIDARG;
    }
    *page_index = 0;
  }
  return S_OK;
}

STDMETHODIMP tsf_candidate_list::SetPageIndex(UINT* page_index,
                                              UINT page_count) {
  if (!page_index)
    return E_INVALIDARG;
  return S_OK;
}

STDMETHODIMP tsf_candidate_list::GetCurrentPage(UINT* page) {
  *page = 0;
  return S_OK;
}

STDMETHODIMP tsf_candidate_list::SetSelection(UINT index) {
  if (!std::in_range<int>(index))
    return E_INVALIDARG;
  ui_->ctx().cinfo.highlighted = static_cast<int>(index);
  return S_OK;
}

STDMETHODIMP tsf_candidate_list::Finalize(void) {
  destroy();
  return S_OK;
}

STDMETHODIMP tsf_candidate_list::Abort(void) {
  if (owner_ && owner_->is_active()) {
    const wil::com_ptr_nothrow<tsf_service> owner(owner_);
    owner->abort_composition(true);
  }
  destroy();
  return S_OK;
}

STDMETHODIMP tsf_candidate_list::SetIntegrationStyle(
    GUID guid_integration_style) {
  return S_OK;
}

STDMETHODIMP tsf_candidate_list::GetSelectionStyle(
    TfIntegratableCandidateListSelectionStyle* selection_style) {
  *selection_style = selection_style_;
  return S_OK;
}

STDMETHODIMP tsf_candidate_list::OnKeyDown(WPARAM w_param,
                                           LPARAM l_param,
                                           BOOL* is_eaten) {
  *is_eaten = owner_ && owner_->is_active();
  return S_OK;
}

STDMETHODIMP tsf_candidate_list::ShowCandidateNumbers(BOOL* is_shown) {
  *is_shown = TRUE;
  return S_OK;
}

STDMETHODIMP tsf_candidate_list::FinalizeExactCompositionString() {
  if (owner_ && owner_->is_active()) {
    const wil::com_ptr_nothrow<tsf_service> owner(owner_);
    owner->abort_composition(false);
  }
  return E_NOTIMPL;
}

void tsf_candidate_list::update_ui(const ipc_context& ctx,
                                   const ipc_status& status) {
  ui_->style().independent_render_mode = style_.independent_render_mode;
  if (ui_->style().inline_preedit) {
    ui_->style().client_caps |= weasel::inline_preedit_capable;
  } else {
    ui_->style().client_caps &= ~weasel::inline_preedit_capable;
  }

  /// In UWP, candidate window will only be shown
  /// if it is owned by active view window
  ui_->update(ctx, status);
  if (ui_started_)
    update_ui_element();

  if (status.composing)
    Show(show_candidate_);
  else
    Show(FALSE);
}

void tsf_candidate_list::update_input_position(RECT const& rc) {
  TSF_DIAGNOSTIC(trace_candidate_bounds(owner_, *ui_, "before_move");)
  ui_->update_input_position(rc);
  TSF_DIAGNOSTIC(trace_candidate_bounds(owner_, *ui_, "after_move");)
}

void tsf_candidate_list::destroy() {
  TSF_TRACE("CandidateDestroy", TSF_OBJECT(owner_));
  Show(FALSE);
  dispose_ui_window();
}

void tsf_candidate_list::destroy_all() {
  Show(FALSE);
  dispose_ui_window_all();
}
ui_style& tsf_candidate_list::style() {
  return style_;
}

HWND tsf_candidate_list::get_active_window() {
  wil::com_ptr_nothrow<ITfDocumentMgr> document_manager;
  wil::com_ptr_nothrow<ITfContext> context;
  wil::com_ptr_nothrow<ITfContextView> context_view;
  wil::com_ptr_nothrow<ITfThreadMgr> thread_manager =
      owner_ ? owner_->get_thread_mgr() : nullptr;

  HWND w = nullptr;

  // Reset current context
  context_document_ = nullptr;

  if (thread_manager != nullptr &&
      SUCCEEDED(thread_manager->GetFocus(document_manager.put())) &&
      document_manager && SUCCEEDED(document_manager->GetTop(context.put())) &&
      context && SUCCEEDED(context->GetActiveView(context_view.put())) &&
      context_view) {
    // Do not reacquire a document after a reentrant owner detach.
    if (owner_)
      context_document_ = context;
    context_view->GetWnd(&w);
  }

  if (w == nullptr)
    w = ::GetFocus();
  return w;
}

HRESULT tsf_candidate_list::update_ui_element() {
  auto manager = ui_element_manager_;
  return manager ? manager->UpdateUIElement(ui_element_id_) : S_OK;
}

void tsf_candidate_list::start_ui() {
  TSF_TRACE("CandidateStartUI", TSF_OBJECT(owner_),
            TSF_VALUE(ui_started_, "started"));
  if (ui_started_ || ui_starting_ || !owner_ || !owner_->is_active())
    return;
  const wil::com_ptr_nothrow<tsf_candidate_list> self(this);
  ui_starting_ = true;
  const auto generation = ui_generation_;
  auto finish = wil::scope_exit([&] { ui_starting_ = false; });
  const wil::com_ptr_nothrow<tsf_service> owner(owner_);
  auto thread_manager = owner->get_thread_mgr();
  wil::com_ptr_nothrow<ITfUIElementMgr> manager;
  if (!thread_manager || FAILED(thread_manager->QueryInterface(manager.put())))
    return;
  if (!ui_->callback())
    ui_->set_ui_callback([this](size_t* const sel, size_t* const hov,
                                bool* const next, bool* const scroll_next) {
      if (owner_ && owner_->is_active()) {
        const wil::com_ptr_nothrow<tsf_service> owner(owner_);
        owner->handle_ui_callback(sel, hov, next, scroll_next);
      }
    });
  DWORD id{};
  if (FAILED(manager->BeginUIElement(this, &show_candidate_, &id)))
    return;
  // The host can deactivate during BeginUIElement. Balance the just-issued
  // registration even if the original owner has already detached.
  if (!owner_ || !owner->is_active() || generation != ui_generation_) {
    manager->EndUIElement(id);
    return;
  }
  ui_element_id_ = id;
  ui_element_manager_ = std::move(manager);
  ui_started_ = true;
  if (show_candidate_) {
    ui_->style() = style_;
    make_ui_window();
    if (!ui_warmed_up_ && ui_->hwnd() != nullptr) {
      ui_->refresh();
      ui_->hide();
      ui_warmed_up_ = true;
    }
  }
}

void tsf_candidate_list::end_ui() {
  TSF_TRACE("CandidateEndUI", TSF_OBJECT(owner_),
            TSF_VALUE(ui_started_, "started"));
  ++ui_generation_;
  if (!ui_started_)
    return;
  const wil::com_ptr_nothrow<tsf_candidate_list> self(this);
  // Invalidate the registration before notifying a potentially reentrant host.
  ui_started_ = false;
  auto manager = std::move(ui_element_manager_);
  const auto id = ui_element_id_;
  ui_element_id_ = 0;
  if (manager)
    manager->EndUIElement(id);
  if (!ui_started_)
    dispose_ui_window();
}

void tsf_candidate_list::detach_owner() {
  owner_ = nullptr;
  context_document_.reset();
  end_ui();
  destroy_all();
}

wil::com_ptr_nothrow<ITfContext> tsf_candidate_list::get_context_document() {
  return context_document_;
}

void tsf_candidate_list::dispose_ui_window() {
  if (ui_ == nullptr) {
    return;
  }

  ui_->destroy();
}

void tsf_candidate_list::dispose_ui_window_all() {
  if (ui_ == nullptr) {
    return;
  }

  // call ui_->destroy(true) to clean resources
  ui_->destroy(true);
  ui_warmed_up_ = false;
}

void tsf_candidate_list::make_ui_window() {
  HWND p = get_active_window();
  ui_->create(p);
}

void tsf_service::update_ui(const ipc_context& ctx, const ipc_status& status) {
  auto candidate = candidate_list_;
  if (candidate)
    candidate->update_ui(ctx, status);
}

void tsf_service::show_ui() {
  if (candidate_list_)
    candidate_list_->Show(TRUE);
}

void tsf_service::hide_ui() {
  if (candidate_list_)
    candidate_list_->Show(FALSE);
}

wil::com_ptr_nothrow<ITfContext> tsf_service::get_ui_context_document() {
  return candidate_list_ ? candidate_list_->get_context_document() : nullptr;
}

void tsf_service::delete_candidate_list() {
  if (candidate_list_)
    candidate_list_->destroy();
}

void tsf_service::select_candidate_on_current_page(size_t index) {
  client_.select_candidate_on_current_page(index);
  // simulate a VK_SELECT presskey to get data back and DoEditSession
  // the simulated keycode must be the one make TranslateKeycode Non-Zero return
  // fix me: are there any better ways?
  std::array<INPUT, 2> inputs{};
  inputs.front().type = INPUT_KEYBOARD;
  // Win32 INPUT exposes the keyboard payload through a tagged union.
  // NOLINTNEXTLINE(cppcoreguidelines-pro-type-union-access)
  inputs.front().ki = {VK_SELECT, 0, 0, 0, 0};
  inputs.back().type = INPUT_KEYBOARD;
  // NOLINTNEXTLINE(cppcoreguidelines-pro-type-union-access)
  inputs.back().ki = {VK_SELECT, 0, KEYEVENTF_KEYUP, 0, 0};
  ::SendInput(static_cast<UINT>(inputs.size()), inputs.data(), sizeof(INPUT));
}

void tsf_service::handle_mouse_page_event(bool* const next_page,
                                          bool* const scroll_next_page) {
  // from scrolling event
  if (scroll_next_page) {
    if (candidate_list_->style().paging_on_scroll)
      client_.change_page(!(*scroll_next_page));
    else {
      UINT current_select = 0, cand_count = 0;
      candidate_list_->GetSelection(&current_select);
      candidate_list_->GetCount(&cand_count);
      bool is_reposition = candidate_list_->is_reposition();
      int offset = *scroll_next_page ? 1 : -1;
      offset = offset * (is_reposition ? -1 : 1);
      const auto index = static_cast<std::int64_t>(current_select) + offset;
      if (index >= 0 && index < cand_count)
        client_.highlight_candidate_on_current_page(static_cast<size_t>(index));
      else {
        key_event ke{0, 0};
        ke.keycode = (index < 0) ? weasel::keysym_code(weasel::keysym::up)
                                 : weasel::keysym_code(weasel::keysym::down);
        client_.process_key_event(ke);
      }
    }
  } else {  // from click event
    client_.change_page(!(*next_page));
  }
  update_composition(edit_session_context_);
}

void tsf_service::handle_mouse_hover_event(const size_t index) {
  UINT current_select = 0;
  candidate_list_->GetSelection(&current_select);

  if (index != current_select) {
    client_.highlight_candidate_on_current_page(index);
    update_composition(edit_session_context_);
  }
}

void tsf_service::handle_ui_callback(size_t* const sel,
                                     size_t* const hov,
                                     bool* const next,
                                     bool* const scroll_next) {
  if (!is_active())
    return;
  TSF_TRACE("CandidateInteraction", TSF_OBJECT(this),
            TSF_VALUE(sel != nullptr, "selection"),
            TSF_VALUE(hov != nullptr, "hover"),
            TSF_VALUE(next != nullptr || scroll_next != nullptr, "page"));
  if (sel)
    select_candidate_on_current_page(*sel);
  else if (hov)
    handle_mouse_hover_event(*hov);
  else if (next || scroll_next)
    handle_mouse_page_event(next, scroll_next);
}
