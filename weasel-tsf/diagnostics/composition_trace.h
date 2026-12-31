#pragma once
#ifdef WEASEL_TSF_DIAGNOSTICS
#include <windows.h>
#include <TraceLoggingProvider.h>
#include <evntrace.h>
#include <source_location>

TRACELOGGING_DECLARE_PROVIDER(composition_trace_provider);

// The opt-in diagnostic build emits numeric state and static metadata.
// ETW is inactive unless an explicit trace session enables the provider.
void initialize_composition_trace() noexcept;

// TraceLogging requires compile-time metadata and its own variadic syntax.
// NOLINTNEXTLINE(cppcoreguidelines-macro-usage)
#define TSF_TRACE(event, ...)                          \
  TraceLoggingWrite(composition_trace_provider, event, \
                    TraceLoggingLevel(TRACE_LEVEL_INFORMATION), __VA_ARGS__)
inline bool tsf_trace_enabled() noexcept {
  return TraceLoggingProviderEnabled(composition_trace_provider,
                                     TRACE_LEVEL_INFORMATION, 0);
}
// TraceLogging requires comma-separated field descriptors, not a tuple.
// NOLINTNEXTLINE(cppcoreguidelines-macro-usage)
#define TSF_RECT(rect)                                          \
  TSF_VALUE((rect).left, "left"), TSF_VALUE((rect).top, "top"), \
      TSF_VALUE((rect).right, "right"), TSF_VALUE((rect).bottom, "bottom")
// TraceLogging field descriptors are macro tokens, not ordinary values.
// NOLINTNEXTLINE(cppcoreguidelines-macro-usage)
#define TSF_OBJECT(object) TraceLoggingPointer(object, "object")
// TraceLogging compiles field names into static metadata.
// NOLINTNEXTLINE(cppcoreguidelines-macro-usage)
#define TSF_VALUE(value, name) TraceLoggingValue(value, name)
// Diagnostic-only declarations must not exist in production builds.
// NOLINTNEXTLINE(cppcoreguidelines-macro-usage)
#define TSF_DIAGNOSTIC(...) __VA_ARGS__
#define TSF_TRACE_CALLER_DECL \
  , std::source_location caller = std::source_location::current()
#define TSF_TRACE_CALLER_DEF , std::source_location caller
#else
// Do not evaluate any provider, metadata or diagnostic-only expressions.
// Compile out trace expressions without evaluating their arguments.
// NOLINTNEXTLINE(cppcoreguidelines-macro-usage)
#define TSF_TRACE(...) ((void)0)
// Compile out diagnostic-only declarations and statements.
// NOLINTNEXTLINE(cppcoreguidelines-macro-usage)
#define TSF_DIAGNOSTIC(...)
#define TSF_TRACE_CALLER_DECL
#define TSF_TRACE_CALLER_DEF
#endif
