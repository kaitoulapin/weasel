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

}  // namespace weasel
