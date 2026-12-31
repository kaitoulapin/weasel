#include "../../weasel-tsf/candidate/tsf_candidate_presentation.h"
#include <gtest/gtest.h>

TEST(TsfCandidatePresentation, InlineMustFinishBeforeCurrentExtent) {
  TsfCandidatePresentation state;
  state.begin(true);
  const auto revision = state.revision();
  EXPECT_TRUE(state.needs_inline(revision));
  EXPECT_FALSE(state.may_position(revision));
  EXPECT_FALSE(state.may_publish(revision));
  EXPECT_TRUE(state.finish_prepare(revision));
  EXPECT_TRUE(state.may_position(revision));
  EXPECT_TRUE(state.may_publish(revision));
  EXPECT_TRUE(state.requires_async_extent(revision));
  EXPECT_FALSE(state.finish_prepare(revision));
}

TEST(TsfCandidatePresentation, SupersededEditCannotReleaseOrPositionNewFrame) {
  TsfCandidatePresentation state;
  state.begin(true);
  const auto old_revision = state.revision();
  state.begin(true);
  const auto revision = state.revision();
  EXPECT_FALSE(state.finish_prepare(old_revision));
  EXPECT_FALSE(state.may_position(old_revision));
  EXPECT_FALSE(state.may_publish(revision));
  EXPECT_TRUE(state.finish_prepare(revision));
  EXPECT_TRUE(state.may_publish(revision));
  state.reset();
  EXPECT_FALSE(state.may_position(revision));
  EXPECT_FALSE(state.may_publish(revision));
  EXPECT_TRUE(state.may_position(state.revision()));
  EXPECT_FALSE(state.may_publish(state.revision()));
}

TEST(TsfCandidatePresentation, NonInlineNeedsOnlyFreshExtent) {
  TsfCandidatePresentation state;
  const auto old_revision = state.revision();
  state.begin(false);
  EXPECT_FALSE(state.needs_inline(state.revision()));
  EXPECT_FALSE(state.may_publish(state.revision()));
  EXPECT_TRUE(state.finish_prepare(state.revision()));
  EXPECT_TRUE(state.may_publish(state.revision()));
  EXPECT_FALSE(state.requires_async_extent(state.revision()));
  EXPECT_FALSE(state.may_position(old_revision));
}
