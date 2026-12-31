#include "composition_trace.h"
#ifdef WEASEL_TSF_DIAGNOSTICS

TRACELOGGING_DEFINE_PROVIDER(composition_trace_provider,
                             "RabbitIME.TsfComposition",
                             (0x9f4e4338,
                              0x3d96,
                              0x4ad7,
                              0xae,
                              0x64,
                              0x4b,
                              0xde,
                              0x3e,
                              0x78,
                              0xd7,
                              0x97));

namespace {
class trace_registration {
 public:
  trace_registration() noexcept {
    TraceLoggingRegister(composition_trace_provider);
  }
  ~trace_registration() noexcept {
    TraceLoggingUnregister(composition_trace_provider);
  }
  trace_registration(const trace_registration&) = delete;
  trace_registration& operator=(const trace_registration&) = delete;
  trace_registration(trace_registration&&) = delete;
  trace_registration& operator=(trace_registration&&) = delete;
};
}  // namespace

void initialize_composition_trace() noexcept {
  static const trace_registration registration;
}
#endif
