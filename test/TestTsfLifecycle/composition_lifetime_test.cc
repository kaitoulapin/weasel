#include "../../weasel-tsf/composition/tsf_composition_lifetime.h"
#include <gtest/gtest.h>

using Lifetime = TsfCompositionLifetime;
using Purpose = Lifetime::Purpose;
using Termination = Lifetime::Termination;

TEST(TsfCompositionLifetime, ExternalInlineTerminationAbortsActiveEngine) {
  Lifetime composition(Purpose::InlinePreedit);
  ASSERT_TRUE(composition.begin_inline_write());
  EXPECT_EQ(composition.host_terminated(true), Termination::AbortEngine);
  EXPECT_TRUE(composition.ended());
  EXPECT_FALSE(composition.begin_inline_write());
  EXPECT_FALSE(composition.begin_commit());
  EXPECT_FALSE(composition.begin_end());
}

TEST(TsfCompositionLifetime, EmptyNonInlinePlaceholderRetainsActiveEngine) {
  Lifetime composition(Purpose::NonInlinePlaceholder);
  EXPECT_EQ(composition.host_terminated(true), Termination::RetainEngine);
  EXPECT_TRUE(composition.ended());

  Lifetime next(Purpose::NonInlinePlaceholder);
  EXPECT_TRUE(next.active());
  EXPECT_EQ(next.host_terminated(false), Termination::AbortEngine);
}

TEST(TsfCompositionLifetime, InlineWriteIntoPreviousPlaceholderAbortsEngine) {
  Lifetime composition(Purpose::NonInlinePlaceholder);
  ASSERT_TRUE(composition.begin_inline_write());
  // The host can terminate synchronously inside SetText, before it returns.
  EXPECT_EQ(composition.host_terminated(true), Termination::AbortEngine);
}

TEST(TsfCompositionLifetime,
     CommitTerminationDoesNotClearAutoSelectedNextWord) {
  Lifetime composition(Purpose::InlinePreedit);
  ASSERT_TRUE(composition.begin_commit());
  EXPECT_EQ(composition.host_terminated(true), Termination::RetainEngine);
  EXPECT_TRUE(composition.ended());
  EXPECT_FALSE(composition.begin_end());

  Lifetime next(Purpose::InlinePreedit);
  EXPECT_TRUE(next.begin_inline_write());
  EXPECT_EQ(next.host_terminated(true), Termination::AbortEngine);
}

TEST(TsfCompositionLifetime, CommitOnlyCompositionDoesNotAbortEngine) {
  Lifetime composition(Purpose::Commit);
  EXPECT_EQ(composition.host_terminated(false), Termination::RetainEngine);
}

TEST(TsfCompositionLifetime, SelfEndNotificationDuringClearIsNotExternalAbort) {
  Lifetime composition(Purpose::InlinePreedit);
  ASSERT_TRUE(composition.begin_end());
  EXPECT_FALSE(composition.begin_end());
  EXPECT_EQ(composition.host_terminated(false), Termination::RetainEngine);
  EXPECT_TRUE(composition.ended());
}

TEST(TsfCompositionLifetime,
     LateSelfEndNotificationCannotRetireNewComposition) {
  Lifetime previous(Purpose::InlinePreedit);
  ASSERT_TRUE(previous.begin_end());
  previous.finish_end();
  Lifetime next(Purpose::InlinePreedit);
  EXPECT_EQ(previous.host_terminated(true), Termination::Ignore);
  EXPECT_TRUE(next.active());
  ASSERT_TRUE(next.begin_inline_write());
  EXPECT_EQ(next.host_terminated(true), Termination::AbortEngine);
}

TEST(TsfCompositionLifetime, DuplicateCallbackCannotAbortTwice) {
  Lifetime composition(Purpose::InlinePreedit);
  EXPECT_EQ(composition.host_terminated(true), Termination::AbortEngine);
  EXPECT_EQ(composition.host_terminated(true), Termination::Ignore);
}

TEST(TsfCompositionLifetime, OptInDiscardOnlyGenuineExternalInlinePreedit) {
  Lifetime inline_preedit(Purpose::InlinePreedit, true);
  EXPECT_EQ(inline_preedit.host_terminated(true), Termination::AbortAndDiscard);
  EXPECT_EQ(inline_preedit.host_terminated(true), Termination::Ignore);
  Lifetime commit(Purpose::InlinePreedit, true);
  ASSERT_TRUE(commit.begin_commit());
  EXPECT_EQ(commit.host_terminated(true), Termination::RetainEngine);
  Lifetime self_end(Purpose::InlinePreedit, true);
  ASSERT_TRUE(self_end.begin_end());
  EXPECT_EQ(self_end.host_terminated(true), Termination::RetainEngine);
  Lifetime placeholder(Purpose::NonInlinePlaceholder, true);
  EXPECT_EQ(placeholder.host_terminated(true), Termination::RetainEngine);
  Lifetime stale_inline(Purpose::InlinePreedit, true);
  EXPECT_EQ(stale_inline.host_terminated(false), Termination::AbortEngine);
}
