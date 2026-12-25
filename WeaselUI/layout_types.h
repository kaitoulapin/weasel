#pragma once

namespace weasel {
inline constexpr int max_candidate_count = 100;

struct corner_rounding {
  bool top_left{true};
  bool bottom_left{true};
  bool top_right{true};
  bool bottom_right{true};
  bool hemispherical{false};
};

struct text_line_metrics {
  int height{};
  int baseline{};
};

template <typename T>
constexpr T max_value(T a) {
  return a;
}
template <typename T, typename... Args>
constexpr T max_value(T a, Args... args) {
  T max_rest = max_value(args...);
  return a > max_rest ? a : max_rest;
}
template <typename T>
constexpr T min_value(T a) {
  return a;
}
template <typename T, typename... Args>
constexpr T min_value(T a, Args... args) {
  T min_rest = min_value(args...);
  return a < min_rest ? a : min_rest;
}

// Align every text role to one baseline; reserve the largest ascent and
// descent even when a particular candidate has no visible comment.
[[nodiscard]] constexpr text_line_metrics shared_line_box(
    text_line_metrics label,
    text_line_metrics candidate,
    text_line_metrics comment) noexcept {
  const int baseline =
      max_value(label.baseline, candidate.baseline, comment.baseline);
  const int below = max_value(label.height - label.baseline,
                              candidate.height - candidate.baseline,
                              comment.height - comment.baseline);
  return {baseline + below, baseline};
}

}  // namespace weasel
