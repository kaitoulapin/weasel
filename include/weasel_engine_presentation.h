#pragma once
#include <weasel_engine_policy.h>
#include <weasel_session_registry.h>
#include <exception>
#include <type_traits>

struct WeaselPresentation;
enum class WeaselSchemaChange : int { Unchanged, Selector, Reload };
enum class WeaselStyleLayer : int { Base, Schema, Colors };
enum class WeaselSchemaIcon : int { Native, Ascii, Full, Half };

struct WeaselNoticeView {
  WeaselNotice notice;
  int show;
  int timeout;
  const char* label;
};

using WeaselApplyStyle = int (*)(void*,
                                 const WeaselConfig*,
                                 WeaselStyleLayer,
                                 const char*);
using WeaselApplyIcon = int (*)(void*, WeaselSchemaIcon, const char*);

extern "C" {
int weasel_presentation_visit_status(WeaselPresentation*,
                                     WeaselSessionRegistry*,
                                     const WeaselEngine*,
                                     uint32_t,
                                     RimeSessionId,
                                     void*,
                                     void (*)(void*,
                                              const WeaselStatusView*,
                                              WeaselSchemaChange));
int weasel_presentation_session_style(WeaselPresentation*,
                                      WeaselSessionRegistry*,
                                      const WeaselEngine*,
                                      uint32_t,
                                      int,
                                      void*,
                                      int (*)(void*,
                                              RimeSessionId,
                                              const char*));
int weasel_presentation_visit_notice(const WeaselPresentation*,
                                     const WeaselEnginePolicy*,
                                     const WeaselEngine*,
                                     int adding,
                                     int counting,
                                     void*,
                                     void (*)(void*, const WeaselNoticeView*));
#if defined(WEASEL_ENGINE_TEST_API)
WeaselPresentation* weasel_presentation_new();
void weasel_presentation_free(WeaselPresentation*);
void weasel_presentation_configure(WeaselPresentation*, const WeaselConfig*);
void weasel_presentation_remember_schema(WeaselPresentation*, const char*);
WeaselSchemaChange weasel_presentation_observe_schema(WeaselPresentation*,
                                                      WeaselSessionRegistry*,
                                                      unsigned int,
                                                      const char*);
#endif
int weasel_presentation_schema_timeout(const WeaselPresentation*,
                                       const WeaselEnginePolicy*);
#if defined(WEASEL_ENGINE_TEST_API)
int weasel_presentation_notification_time(const WeaselPresentation*);
#endif
void weasel_presentation_base(WeaselPresentation*,
                              const WeaselConfig*,
                              int dark,
                              void*,
                              WeaselApplyStyle);
void weasel_presentation_schema(const WeaselPresentation*,
                                const WeaselEngine*,
                                const char*,
                                void*,
                                WeaselApplyStyle,
                                WeaselApplyIcon);
}

namespace weasel::engine {
template <typename Fn>
bool WithPresentationStatus(WeaselPresentation* state,
                            WeaselSessionRegistry* registry,
                            const WeaselEngine* engine,
                            uint32_t id,
                            RimeSessionId session,
                            Fn&& fn) {
  struct Visitor {
    std::remove_reference_t<Fn>& callback;
    std::exception_ptr error;
  } visitor{fn, nullptr};
  const bool found = weasel_presentation_visit_status(
      state, registry, engine, id, session, &visitor,
      [](void* context, const WeaselStatusView* view,
         WeaselSchemaChange change) noexcept {
        auto& visitor = *static_cast<Visitor*>(context);
        try {
          visitor.callback(*view, change);
        } catch (...) {
          visitor.error = std::current_exception();
        }
      });
  if (visitor.error)
    std::rethrow_exception(visitor.error);
  return found;
}

template <typename Fn>
bool SessionStyle(WeaselPresentation* state,
                  WeaselSessionRegistry* registry,
                  const WeaselEngine* engine,
                  uint32_t id,
                  bool created,
                  Fn&& fn) {
  struct Visitor {
    std::remove_reference_t<Fn>& callback;
    std::exception_ptr error;
  } visitor{fn, nullptr};
  const bool found = weasel_presentation_session_style(
      state, registry, engine, id, created, &visitor,
      [](void* context, RimeSessionId session,
         const char* schema) noexcept -> int {
        auto& visitor = *static_cast<Visitor*>(context);
        try {
          visitor.callback(session, schema);
          return 1;
        } catch (...) {
          visitor.error = std::current_exception();
          return 0;
        }
      });
  if (visitor.error)
    std::rethrow_exception(visitor.error);
  return found;
}

template <typename Fn>
bool WithNotice(const WeaselPresentation* state,
                const WeaselEnginePolicy* policy,
                const WeaselEngine* engine,
                bool adding,
                bool counting,
                Fn&& fn) {
  struct Visitor {
    std::remove_reference_t<Fn>& callback;
    std::exception_ptr error;
  } visitor{fn, nullptr};
  const bool found = weasel_presentation_visit_notice(
      state, policy, engine, adding, counting, &visitor,
      [](void* context, const WeaselNoticeView* view) noexcept {
        auto& visitor = *static_cast<Visitor*>(context);
        try {
          visitor.callback(*view);
        } catch (...) {
          visitor.error = std::current_exception();
        }
      });
  if (visitor.error)
    std::rethrow_exception(visitor.error);
  return found;
}

// Borrowed config and strings are callback scoped. Never unwind across Rust.
template <typename Style, typename Icon>
struct StyleVisitor {
  Style& style;
  Icon& icon;
  std::exception_ptr error;
  static int Apply(void* user,
                   const WeaselConfig* config,
                   WeaselStyleLayer layer,
                   const char* name) noexcept {
    auto& state = *static_cast<StyleVisitor*>(user);
    try {
      state.style(config, layer, name);
      return 1;
    } catch (...) {
      state.error = std::current_exception();
      return 0;
    }
  }
  static int ApplyIcon(void* user,
                       WeaselSchemaIcon kind,
                       const char* name) noexcept {
    auto& state = *static_cast<StyleVisitor*>(user);
    try {
      state.icon(kind, name);
      return 1;
    } catch (...) {
      state.error = std::current_exception();
      return 0;
    }
  }
  void Rethrow() {
    if (error)
      std::rethrow_exception(error);
  }
};

template <typename Style>
void BaseStyle(WeaselPresentation* state,
               const WeaselConfig* config,
               bool dark,
               Style&& style) {
  auto unused = [](WeaselSchemaIcon, const char*) {};
  StyleVisitor<std::remove_reference_t<Style>, decltype(unused)> visitor{
      style, unused, nullptr};
  weasel_presentation_base(state, config, dark, &visitor,
                           decltype(visitor)::Apply);
  visitor.Rethrow();
}

template <typename Style, typename Icon>
void SchemaStyle(const WeaselPresentation* state,
                 const WeaselEngine* engine,
                 const char* schema,
                 Style&& style,
                 Icon&& icon) {
  StyleVisitor<std::remove_reference_t<Style>, std::remove_reference_t<Icon>>
      visitor{style, icon, nullptr};
  weasel_presentation_schema(state, engine, schema, &visitor,
                             decltype(visitor)::Apply,
                             decltype(visitor)::ApplyIcon);
  visitor.Rethrow();
}
}  // namespace weasel::engine
