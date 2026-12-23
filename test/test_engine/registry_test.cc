#include <gtest/gtest.h>
#include <weasel_session_registry.h>

#include <algorithm>
#include <chrono>
#include <iostream>
#include <map>
#include <memory>
#include <vector>

namespace {
RimeSessionId next_native = 0;
RimeSessionId FakeCreate() {
  return ++next_native;
}

TEST(SessionRegistry, LookupParityAndBenchmark) {
  RimeApi api = *rime_get_api();
  api.create_session = FakeCreate;
  std::unique_ptr<WeaselEngine, decltype(&weasel_engine_free)> engine{
      weasel_engine_new(&api), weasel_engine_free};
  std::unique_ptr<WeaselSessionRegistry, decltype(&weasel_sessions_free)>
      registry{weasel_sessions_new(42), weasel_sessions_free};
  ASSERT_NE(engine, nullptr);
  ASSERT_NE(registry, nullptr);
  next_native = 0;
  std::map<uint32_t, RimeSessionId> legacy;
  std::vector<uint32_t> ids;
  for (size_t i = 0; i < 16; ++i) {
    const auto ipc = weasel_sessions_create(registry.get(), engine.get());
    ASSERT_NE(ipc, 0u);
    legacy.emplace(ipc, next_native);
    ids.push_back(ipc);
    EXPECT_EQ(weasel_sessions_lookup(registry.get(), ipc), next_native);
  }
  EXPECT_EQ(weasel_sessions_lookup(registry.get(), 0), 0u);
  constexpr int iterations = 500000;
  auto measure = [&](auto&& lookup) {
    RimeSessionId total = 0;
    const auto begin = std::chrono::steady_clock::now();
    for (int i = 0; i < iterations; ++i)
      total += lookup(ids[i % ids.size()]);
    const auto elapsed = std::chrono::steady_clock::now() - begin;
    EXPECT_EQ(total, 4250000u);
    return std::chrono::duration<double, std::nano>(elapsed).count() /
           iterations;
  };
  double native = 1e9, rust = 1e9;
  for (int i = 0; i < 5; ++i) {
    native = std::min(native, measure([&](auto id) { return legacy.at(id); }));
    rust = std::min(rust, measure([&](auto id) {
                      return weasel_sessions_lookup(registry.get(), id);
                    }));
  }
  std::cout << "Session identity lookup (16 sessions): native " << native
            << " ns, Rust " << rust << " ns per read\n";
}
}  // namespace
