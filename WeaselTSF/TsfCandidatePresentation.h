#pragma once

#include <cstdint>

// Pure UI publication policy. A queued read or write is tied to the response
// it was scheduled for, never to whatever response happens to be pending
// when TSF finally grants the edit session.
class TsfCandidatePresentation {
 public:
  using Revision = std::uint64_t;

  void begin(bool inline_preedit) noexcept {
    ++revision_;
    phase_ = inline_preedit ? Phase::AwaitingInline : Phase::AwaitingStart;
  }

  void reset() noexcept {
    ++revision_;
    phase_ = Phase::Idle;
  }

  Revision revision() const noexcept { return revision_; }
  bool pending() const noexcept { return phase_ != Phase::Idle; }
  bool matches(Revision revision) const noexcept {
    return pending() && revision == revision_;
  }
  bool needs_inline(Revision revision) const noexcept {
    return matches(revision) && phase_ == Phase::AwaitingInline;
  }
  bool needs_prepare(Revision revision) const noexcept {
    return matches(revision) &&
           (phase_ == Phase::AwaitingInline || phase_ == Phase::AwaitingStart);
  }
  bool finish_prepare(Revision revision) noexcept {
    if (!needs_prepare(revision))
      return false;
    phase_ = needs_inline(revision) ? Phase::AwaitingInlineExtent
                                    : Phase::AwaitingExtent;
    return true;
  }
  bool requires_async_extent(Revision revision) const noexcept {
    return matches(revision) && phase_ == Phase::AwaitingInlineExtent;
  }
  bool may_position(Revision revision) const noexcept {
    return revision == revision_ &&
           (phase_ == Phase::Idle || phase_ == Phase::AwaitingExtent ||
            phase_ == Phase::AwaitingInlineExtent);
  }
  bool may_publish(Revision revision) const noexcept {
    return matches(revision) && may_position(revision);
  }

 private:
  enum class Phase {
    Idle,
    AwaitingStart,
    AwaitingInline,
    AwaitingExtent,
    AwaitingInlineExtent
  };
  Revision revision_{};
  Phase phase_{Phase::Idle};
};