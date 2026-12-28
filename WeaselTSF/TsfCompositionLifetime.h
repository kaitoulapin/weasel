#pragma once

// One state per TSF composition, also retained by queued edit sessions.
class TsfCompositionLifetime {
 public:
  enum class Purpose { InlinePreedit, NonInlinePlaceholder, Commit };
  enum class Termination { Ignore, RetainEngine, AbortEngine, AbortAndDiscard };

  explicit TsfCompositionLifetime(Purpose purpose,
                                  bool discard_external = false) noexcept
      : purpose_(purpose), discard_external_(discard_external) {}

  bool active() const noexcept { return phase_ == Phase::Active; }
  bool ended() const noexcept { return phase_ == Phase::Ended; }

  bool begin_inline_write() noexcept {
    if (!active())
      return false;
    purpose_ = Purpose::InlinePreedit;
    return true;
  }

  bool begin_commit() noexcept {
    if (!active())
      return false;
    purpose_ = Purpose::Commit;
    return true;
  }

  bool begin_end() noexcept {
    if (!active())
      return false;
    phase_ = Phase::Ending;
    return true;
  }

  void finish_end() noexcept { phase_ = Phase::Ended; }

  Termination host_terminated(bool engine_composing) noexcept {
    if (ended())
      return Termination::Ignore;
    // A commit or explicit end already owns the transition. In particular,
    // an auto-commit may have advanced the engine to a different composition.
    const bool retain =
        phase_ == Phase::Ending || purpose_ == Purpose::Commit ||
        (purpose_ == Purpose::NonInlinePlaceholder && engine_composing);
    phase_ = Phase::Ended;
    if (retain)
      return Termination::RetainEngine;
    return discard_external_ && purpose_ == Purpose::InlinePreedit &&
                   engine_composing
               ? Termination::AbortAndDiscard
               : Termination::AbortEngine;
  }

 private:
  enum class Phase { Active, Ending, Ended };
  Purpose purpose_;
  const bool discard_external_;
  Phase phase_{Phase::Active};
};
