#pragma once
#include <cstdint>

struct WeaselEngine;
struct WeaselSessionRegistry;

// Temporarily borrowed from the native presentation host. Both handles
// remain stable until the Rust listener and all its callbacks stop.
struct weasel_engine_binding {
  const WeaselEngine* engine = nullptr;
  WeaselSessionRegistry* registry = nullptr;
  std::uint32_t trace_requests = 0;
};
