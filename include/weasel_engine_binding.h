#pragma once
#include <cstdint>

struct WeaselEngine;
struct WeaselSessionRegistry;
struct WeaselEnginePolicy;
struct WeaselPresentation;
struct WeaselConfig;
struct WeaselRuntimeTraits;
// Retain the existing renderer ABI enum name at the native boundary.
// NOLINTNEXTLINE(readability-identifier-naming)
enum class WeaselStyleLayer : int;

// Borrowed from Rust Runtime. Native UI never frees these objects.
// Valid until the Server is destroyed; access under the dispatch gate.
struct weasel_engine_view {
  WeaselEngine* engine;
  WeaselSessionRegistry* registry;
  WeaselEnginePolicy* policy;
  WeaselPresentation* presentation;
};

struct weasel_server_options {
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
