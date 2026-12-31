#include <gtest/gtest.h>

import weasel.tsf.composition_lifetime;

using Lifetime = tsf_composition_lifetime;
using Purpose = Lifetime::purpose;
using Termination = Lifetime::termination;

TEST(TsfCompositionLifetime, ExternalInlineTerminationAbortsActiveEngine) {
  Lifetime composition(Purpose::inline_preedit);
  ASSERT_TRUE(composition.begin_inline_write());
  EXPECT_EQ(composition.host_terminated(true), Termination::abort_engine);
  EXPECT_TRUE(composition.ended());
  EXPECT_FALSE(composition.begin_inline_write());
  EXPECT_FALSE(composition.begin_commit());
  EXPECT_FALSE(composition.begin_end());
}

TEST(TsfCompositionLifetime, EmptyNonInlinePlaceholderRetainsActiveEngine) {
  Lifetime composition(Purpose::non_inline_placeholder);
  EXPECT_EQ(composition.host_terminated(true), Termination::retain_engine);
  EXPECT_TRUE(composition.ended());

  Lifetime next(Purpose::non_inline_placeholder);
  EXPECT_TRUE(next.active());
  EXPECT_EQ(next.host_terminated(false), Termination::abort_engine);
}

TEST(TsfCompositionLifetime, InlineWriteIntoPreviousPlaceholderAbortsEngine) {
  Lifetime composition(Purpose::non_inline_placeholder);
  ASSERT_TRUE(composition.begin_inline_write());
  // The host can terminate synchronously inside SetText, before it returns.
  EXPECT_EQ(composition.host_terminated(true), Termination::abort_engine);
}

TEST(TsfCompositionLifetime,
     CommitTerminationDoesNotClearAutoSelectedNextWord) {
  Lifetime composition(Purpose::inline_preedit);
  ASSERT_TRUE(composition.begin_commit());
  EXPECT_EQ(composition.host_terminated(true), Termination::retain_engine);
  EXPECT_TRUE(composition.ended());
  EXPECT_FALSE(composition.begin_end());

  Lifetime next(Purpose::inline_preedit);
  EXPECT_TRUE(next.begin_inline_write());
  EXPECT_EQ(next.host_terminated(true), Termination::abort_engine);
}

TEST(TsfCompositionLifetime, CommitOnlyCompositionDoesNotAbortEngine) {
  Lifetime composition(Purpose::commit);
  EXPECT_EQ(composition.host_terminated(false), Termination::retain_engine);
}

TEST(TsfCompositionLifetime, SelfEndNotificationDuringClearIsNotExternalAbort) {
  Lifetime composition(Purpose::inline_preedit);
  ASSERT_TRUE(composition.begin_end());
  EXPECT_FALSE(composition.begin_end());
  EXPECT_EQ(composition.host_terminated(false), Termination::retain_engine);
  EXPECT_TRUE(composition.ended());
}

TEST(TsfCompositionLifetime,
     LateSelfEndNotificationCannotRetireNewComposition) {
  Lifetime previous(Purpose::inline_preedit);
  ASSERT_TRUE(previous.begin_end());
  previous.finish_end();
  Lifetime next(Purpose::inline_preedit);
  EXPECT_EQ(previous.host_terminated(true), Termination::ignore);
  EXPECT_TRUE(next.active());
  ASSERT_TRUE(next.begin_inline_write());
  EXPECT_EQ(next.host_terminated(true), Termination::abort_engine);
}

TEST(TsfCompositionLifetime, DuplicateCallbackCannotAbortTwice) {
  Lifetime composition(Purpose::inline_preedit);
  EXPECT_EQ(composition.host_terminated(true), Termination::abort_engine);
  EXPECT_EQ(composition.host_terminated(true), Termination::ignore);
}

TEST(TsfCompositionLifetime, OptInDiscardOnlyGenuineExternalInlinePreedit) {
  Lifetime inline_preedit(Purpose::inline_preedit, true);
  EXPECT_EQ(inline_preedit.host_terminated(true),
            Termination::abort_and_discard);
  EXPECT_EQ(inline_preedit.host_terminated(true), Termination::ignore);
  Lifetime commit(Purpose::inline_preedit, true);
  ASSERT_TRUE(commit.begin_commit());
  EXPECT_EQ(commit.host_terminated(true), Termination::retain_engine);
  Lifetime self_end(Purpose::inline_preedit, true);
  ASSERT_TRUE(self_end.begin_end());
  EXPECT_EQ(self_end.host_terminated(true), Termination::retain_engine);
  Lifetime placeholder(Purpose::non_inline_placeholder, true);
  EXPECT_EQ(placeholder.host_terminated(true), Termination::retain_engine);
  Lifetime stale_inline(Purpose::inline_preedit, true);
  EXPECT_EQ(stale_inline.host_terminated(false), Termination::abort_engine);
}
