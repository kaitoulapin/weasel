#pragma once
#include <cstdint>

struct WeaselEngine;
struct WeaselSessionRegistry;
struct WeaselEnginePolicy;
struct WeaselPresentation;
struct WeaselConfig;
// Retain the existing renderer ABI enum name at the native boundary.
// NOLINTNEXTLINE(readability-identifier-naming)
enum class WeaselStyleLayer : int;

// Temporarily borrowed from the native presentation host. All handles stay
// stable until the Rust listener and all its callbacks stop.
struct weasel_engine_binding {
  WeaselEngine* engine = nullptr;
  WeaselSessionRegistry* registry = nullptr;
  WeaselEnginePolicy* policy = nullptr;
  WeaselPresentation* presentation = nullptr;
  std::uint32_t trace_requests = 0;
  std::uint32_t ascii_enable = 0;
  std::uint32_t ascii_disable = 0;
};

// Windows environment facts only; Rust makes startup/maintenance decisions.
struct weasel_service_environment {
  int deployer_running;
  int render;
  int dark;
};
