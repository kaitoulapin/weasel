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

#define TSF_TRACE(event, ...)                          \
  TraceLoggingWrite(composition_trace_provider, event, \
                    TraceLoggingLevel(TRACE_LEVEL_INFORMATION), __VA_ARGS__)
#define TSF_TRACE_ENABLED()                               \
  TraceLoggingProviderEnabled(composition_trace_provider, \
                              TRACE_LEVEL_INFORMATION, 0)
#define TSF_RECT(rect)                                          \
  TSF_VALUE((rect).left, "left"), TSF_VALUE((rect).top, "top"), \
      TSF_VALUE((rect).right, "right"), TSF_VALUE((rect).bottom, "bottom")
#define TSF_OBJECT(object) TraceLoggingPointer(object, "object")
#define TSF_VALUE(value, name) TraceLoggingValue(value, name)
#define TSF_DIAGNOSTIC(...) __VA_ARGS__
#define TSF_TRACE_CALLER_DECL \
  , std::source_location caller = std::source_location::current()
#define TSF_TRACE_CALLER_DEF , std::source_location caller
#else
// Do not evaluate any provider, metadata or diagnostic-only expressions.
#define TSF_TRACE(...) ((void)0)
#define TSF_DIAGNOSTIC(...)
#define TSF_TRACE_CALLER_DECL
#define TSF_TRACE_CALLER_DEF
#endif
