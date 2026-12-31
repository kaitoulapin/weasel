#include <windows.h>
#include <msctf.h>
#include <wil/com.h>
#include <ipc/model.h>
#include <ipc/key_event.h>
#include <gtest/gtest.h>
#include <functional>
#include <memory>

import weasel.tsf.key_dispatch;
import weasel.tsf.key_translation;
import weasel.tsf.reconnect_state;
import weasel.tsf.pending_candidate;
import weasel.tsf.candidate_presentation;
import weasel.tsf.active_composition;
import weasel.tsf.composition_lifetime;

TEST(TsfKeyDispatch, DuplicateTestsAndActualEventsConsumeOnlyOnce) {
  tsf_key_dispatch state;
  EXPECT_FALSE(state.skip_test_down());
  state.acknowledge_down();
  EXPECT_TRUE(state.skip_test_down());
  EXPECT_TRUE(state.consume_down());
  EXPECT_FALSE(state.consume_down());
  EXPECT_FALSE(state.skip_test_up());
  state.acknowledge_up();
  EXPECT_TRUE(state.skip_test_up());
  EXPECT_TRUE(state.consume_up());
  EXPECT_FALSE(state.consume_up());
  state.acknowledge_down();
  EXPECT_FALSE(state.skip_test_up());
  EXPECT_FALSE(state.consume_down());
  state.acknowledge_up();
  state.reset();
  EXPECT_FALSE(state.consume_up());
}

TEST(TsfKeyDispatch, CapsLockCompensationIsInstanceLocalAndBounded) {
  tsf_key_dispatch first, second;
  const auto caps = weasel::keysym_code(weasel::keysym::caps_lock);
  const auto release = weasel::modifier_mask(weasel::key_modifier::release);
  const weasel::key_event down(caps, 0), up(caps, release);
  first.caps_lock().finish(down, true);
  EXPECT_TRUE(first.caps_lock().consumes_release(up));
  EXPECT_FALSE(second.caps_lock().consumes_release(up));
  first.caps_lock().begin_compensation();
  first.caps_lock().injection_result(2);
  first.caps_lock().finish(up, true);
  EXPECT_TRUE(first.caps_lock().simulating());
  EXPECT_FALSE(second.caps_lock().simulating());
  EXPECT_FALSE(first.caps_lock().consumes_release(up));
  first.caps_lock().finish(down, false);
  EXPECT_FALSE(first.caps_lock().simulating());
  first.caps_lock().begin_compensation();
  first.caps_lock().injection_result(0);
  EXPECT_FALSE(first.caps_lock().simulating());
  first.caps_lock().finish(down, true);
  first.caps_lock().abandon_previous();
  EXPECT_FALSE(first.caps_lock().consumes_release(up));
  first.caps_lock().begin_compensation();
  first.reset();
  EXPECT_FALSE(first.caps_lock().simulating());
  EXPECT_FALSE(first.caps_lock().consumes_release(up));
}

TEST(TsfReconnectState, ExactRetryThresholdAndDeadline) {
  tsf_reconnect_state state;
  EXPECT_FALSE(state.waiting(0));
  for (int i = 0; i < 5; ++i)
    EXPECT_FALSE(state.attempt_requires_probe());
  EXPECT_TRUE(state.attempt_requires_probe());
  state.reset_attempts();
  EXPECT_FALSE(state.attempt_requires_probe());
  state.defer(1000);
  EXPECT_TRUE(state.waiting(1249));
  EXPECT_FALSE(state.waiting(1250));
  state.reset();
  EXPECT_FALSE(state.waiting(0));
  EXPECT_FALSE(state.attempt_requires_probe());
}

TEST(TsfPendingCandidate, RevisionAndOwnershipRemainIndependent) {
  tsf_pending_candidate pending;
  auto first = std::make_shared<weasel::ipc_context>();
  weasel::ipc_status status{};
  status.composing = true;
  pending.begin(first, {}, status, true);
  const auto revision = pending.presentation().revision();
  EXPECT_TRUE(pending.presentation().needs_inline(revision));
  EXPECT_EQ(pending.context(), first);
  EXPECT_TRUE(pending.status().composing);
  auto replacement = std::make_shared<weasel::ipc_context>();
  pending.begin(replacement, {}, status, false);
  EXPECT_FALSE(pending.presentation().matches(revision));
  EXPECT_EQ(pending.take_context(), replacement);
  EXPECT_FALSE(pending.context());
  pending.mark_not_composing();
  EXPECT_FALSE(pending.status().composing);
  pending.reset();
  EXPECT_FALSE(pending.presentation().pending());
  EXPECT_FALSE(pending.matches(nullptr, revision));
}

namespace {
class FakeComposition final : public ITfComposition {
 public:
  STDMETHODIMP QueryInterface(REFIID iid, void** out) override {
    if (!out)
      return E_INVALIDARG;
    *out = nullptr;
    if (iid != IID_IUnknown && iid != IID_ITfComposition)
      return E_NOINTERFACE;
    *out = static_cast<ITfComposition*>(this);
    AddRef();
    return S_OK;
  }
  STDMETHODIMP_(ULONG) AddRef() override { return ++refs; }
  STDMETHODIMP_(ULONG) Release() override {
    if (on_release)
      on_release();
    return --refs;
  }
  STDMETHODIMP GetRange(ITfRange**) override { return E_NOTIMPL; }
  STDMETHODIMP ShiftStart(TfEditCookie, ITfRange*) override {
    return E_NOTIMPL;
  }
  STDMETHODIMP ShiftEnd(TfEditCookie, ITfRange*) override { return E_NOTIMPL; }
  STDMETHODIMP EndComposition(TfEditCookie) override { return E_NOTIMPL; }

  ULONG refs = 1;
  std::function<void()> on_release;
};
}  // namespace

TEST(TsfActiveComposition, OldReferenceRetainedUntilNewStateInstalled) {
  FakeComposition first, second;
  tsf_active_composition active;
  auto old_lifetime = std::make_shared<tsf_composition_lifetime>(
      tsf_composition_lifetime::purpose::inline_preedit);
  auto new_lifetime = std::make_shared<tsf_composition_lifetime>(
      tsf_composition_lifetime::purpose::commit);
  wil::com_ptr_nothrow<ITfComposition> a;
  first.AddRef();
  a.attach(&first);
  auto unused = active.replace(std::move(a), old_lifetime);
  EXPECT_FALSE(unused);
  EXPECT_EQ(first.refs, 2u);
  first.on_release = [&] {
    EXPECT_EQ(active.current().get(), &second);
    EXPECT_EQ(active.lifetime(), new_lifetime);
  };
  wil::com_ptr_nothrow<ITfComposition> b;
  second.AddRef();
  b.attach(&second);
  auto previous = active.replace(std::move(b), new_lifetime);
  EXPECT_EQ(previous.get(), &first);
  EXPECT_EQ(first.refs, 2u);
  previous.reset();
  EXPECT_EQ(first.refs, 1u);
  active.reset();
  EXPECT_FALSE(active.current());
  EXPECT_FALSE(active.lifetime());
  EXPECT_EQ(second.refs, 1u);
}
