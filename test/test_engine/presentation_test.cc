#include <gtest/gtest.h>
#define NOMINMAX
#include <windows.h>
#include <WeaselIPCData.h>
#include <algorithm>
#include <chrono>
#include <iostream>
#include <memory>
#include <string>
#include <tuple>
#include <vector>
#include <weasel_engine_presentation.h>
#include <weasel_engine_runtime.h>
#include "fixture.h"

namespace {
using namespace weasel::test;
using namespace weasel;

using PresentationPtr =
    std::unique_ptr<WeaselPresentation, decltype(&weasel_presentation_free)>;
using RegistryPtr =
    std::unique_ptr<WeaselSessionRegistry, decltype(&weasel_sessions_free)>;
using Layer = std::tuple<WeaselStyleLayer, std::string, std::string>;

TEST_F(EngineFixture, PresentationLayersAndIconFallbackMatchLegacy) {
  std::ofstream(root / "shared/weasel.yaml") << R"yaml(config_version: '1.0'
show_notifications_time: 321
show_notifications: [schema]
style:
  color_scheme: global_light
  color_scheme_dark: global_dark
  font_face: Segoe UI
  font_point: 17
preset_color_schemes:
  global_light:
    back_color: '0x123456'
  global_dark:
    back_color: '0xabcdef'
)yaml";
  const auto shared = Utf8(root / "shared");
  const auto user = Utf8(root / "user");
  const auto log = Utf8(root / "log");
  const WeaselRuntimeTraits traits{shared.c_str(),
                                   user.c_str(),
                                   nullptr,
                                   "Weasel engine test",
                                   "weasel-test",
                                   "1.0",
                                   "rime.weasel.presentation.test",
                                   log.c_str()};
  std::unique_ptr<WeaselEngine, decltype(&weasel_engine_free)> engine(
      weasel_engine_prepare(&traits), weasel_engine_free);
  ASSERT_NE(engine, nullptr);
  ASSERT_GE(weasel_engine_start(engine.get()), 0);
  auto* api = rime_get_api();
  ASSERT_TRUE(api->deploy_config_file("weasel.yaml", "config_version"));
  auto base = engine::OpenConfig(engine.get(), "weasel");
  auto schema = engine::OpenSchema(engine.get(), "fixture");
  ASSERT_NE(base, nullptr);
  ASSERT_NE(schema, nullptr);

  PresentationPtr state(weasel_presentation_new(), weasel_presentation_free);
  std::unique_ptr<WeaselEnginePolicy, decltype(&weasel_policy_free)> policy(
      weasel_policy_new(), weasel_policy_free);
  weasel_presentation_configure(state.get(), base.get());
  weasel_policy_load_notifications(policy.get(), base.get(), true);
  EXPECT_EQ(weasel_presentation_notification_time(state.get()), 321);
  EXPECT_EQ(weasel_presentation_schema_timeout(state.get(), policy.get()), 321);

  auto source = [](const WeaselConfig* config) {
    char schema_id[256]{};
    return weasel_engine_config_string(config, "schema/schema_id", schema_id,
                                       255)
               ? std::string(schema_id)
               : std::string("weasel");
  };

  for (bool dark : {false, true}) {
    SCOPED_TRACE(dark);
    std::vector<Layer> expected, observed;
    UIStyle old_style{}, new_style{};
    auto record = [&](std::vector<Layer>& layers, UIStyle& style,
                      const WeaselConfig* config, WeaselStyleLayer layer,
                      const char* name) {
      layers.emplace_back(layer, source(config), name);
      ResolveUIStyle(engine::StyleReader(config), style,
                     layer == WeaselStyleLayer::Base, name,
                     layer == WeaselStyleLayer::Colors);
    };
    char name[256]{};
    record(expected, old_style, base.get(), WeaselStyleLayer::Base, "");
    if (dark && weasel_engine_config_string(
                    base.get(), "style/color_scheme_dark", name, 255))
      record(expected, old_style, base.get(), WeaselStyleLayer::Colors, name);
    engine::BaseStyle(state.get(), base.get(), dark,
                      [&](auto cfg, auto layer, const char* theme) {
                        record(observed, new_style, cfg, layer, theme);
                      });

    record(expected, old_style, schema.get(), WeaselStyleLayer::Schema, "");
    if (weasel_engine_config_string(
            schema.get(),
            dark ? "style/color_scheme_dark" : "style/color_scheme", name,
            255)) {
      const auto key = std::string("preset_color_schemes/") + name;
      const auto* colors =
          weasel_engine_config_is_map(schema.get(), key.c_str()) ? schema.get()
                                                                 : base.get();
      record(expected, old_style, colors, WeaselStyleLayer::Colors, name);
    }
    std::vector<std::pair<WeaselSchemaIcon, std::string>> icons;
    engine::SchemaStyle(
        state.get(), engine.get(), "fixture",
        [&](auto cfg, auto layer, const char* theme) {
          record(observed, new_style, cfg, layer, theme);
        },
        [&](WeaselSchemaIcon kind, const char* path) {
          icons.emplace_back(kind, path ? path : "");
        });
    EXPECT_EQ(observed, expected);
    EXPECT_EQ(observed.back(),
              (Layer{WeaselStyleLayer::Colors, dark ? "weasel" : "fixture",
                     dark ? "global_dark" : "schema_light"}));
#define STYLE_INT(field) EXPECT_EQ(new_style.field, old_style.field) << #field;
#define STYLE_FLAG(field) STYLE_INT(field)
#define STYLE_ENUM(field) STYLE_INT(field)
#define STYLE_COLOR(field) STYLE_INT(field)
#include "../../rust/weasel-core/fields.inc"
#undef STYLE_COLOR
#undef STYLE_ENUM
#undef STYLE_FLAG
#undef STYLE_INT
    EXPECT_EQ(new_style.font_face, old_style.font_face);
    EXPECT_EQ(new_style.label_font_face, old_style.label_font_face);
    EXPECT_EQ(new_style.comment_font_face, old_style.comment_font_face);
    EXPECT_EQ(new_style.label_text_format, old_style.label_text_format);
    EXPECT_EQ(new_style.mark_text, old_style.mark_text);
    EXPECT_EQ(icons, (std::vector<std::pair<WeaselSchemaIcon, std::string>>{
                         {WeaselSchemaIcon::Native, "native.ico"},
                         {WeaselSchemaIcon::Ascii, "ascii.ico"},
                         {WeaselSchemaIcon::Full, ""},
                         {WeaselSchemaIcon::Half, "half.ico"}}));
  }
  // An exception raised by native rendering propagates only after the Rust
  // config handles have been dropped; later calls still succeed.
  EXPECT_THROW(engine::SchemaStyle(
                   state.get(), engine.get(), "fixture",
                   [](auto, auto, auto) { throw std::runtime_error("native"); },
                   [](auto, auto) { ADD_FAILURE(); }),
               std::runtime_error);
  bool called = false;
  engine::SchemaStyle(
      state.get(), engine.get(), "fixture",
      [&](auto, auto, auto) { called = true; }, [](auto, auto) {});
  EXPECT_TRUE(called);
  weasel_policy_load_notifications(policy.get(), schema.get(), false);
  EXPECT_EQ(weasel_presentation_schema_timeout(state.get(), policy.get()), 0);

  RegistryPtr registry(weasel_sessions_new(123), weasel_sessions_free);
  const auto id = weasel_sessions_create(registry.get(), engine.get());
  ASSERT_NE(id, 0u);
  weasel_presentation_remember_schema(state.get(), "fixture");
  weasel_sessions_set_synced(registry.get(), id, true);
  EXPECT_EQ(weasel_presentation_observe_schema(state.get(), registry.get(), id,
                                               "fixture"),
            WeaselSchemaChange::Unchanged);
  EXPECT_TRUE(weasel_sessions_synced(registry.get(), id));
  EXPECT_EQ(weasel_presentation_observe_schema(state.get(), registry.get(), id,
                                               ".default"),
            WeaselSchemaChange::Selector);
  EXPECT_FALSE(weasel_sessions_synced(registry.get(), id));
  EXPECT_EQ(weasel_presentation_observe_schema(state.get(), registry.get(), id,
                                               "fixture"),
            WeaselSchemaChange::Reload);
  const auto native_id = weasel_sessions_lookup(registry.get(), id);
  ASSERT_TRUE(weasel_engine_select_schema(engine.get(), native_id, "fixture"));
  engine::WithNotification(engine.get(), [](const auto&) {});
  // Exercise the integrated queue + policy adapter using real notifications.
  weasel_policy_load_notifications(policy.get(), base.get(), true);
  // The base fixture enables schema only. An ASCII notification is recorded
  // but remains invisible until a compatible policy is restored.
  weasel_engine_set_option(engine.get(), native_id, "ascii_mode", True);
  ASSERT_TRUE(engine::WithNotice(state.get(), policy.get(), engine.get(), false,
                                 false, [](const auto& notice) {
                                   EXPECT_EQ(notice.notice,
                                             WeaselNotice::Ascii);
                                   EXPECT_FALSE(notice.show);
                                   EXPECT_EQ(notice.timeout, 0);
                                   EXPECT_STREQ(notice.label, "ASCII");
                                 }));
  EXPECT_FALSE(engine::WithNotice(state.get(), policy.get(), engine.get(),
                                  false, false, [](const auto&) {}));
  weasel_policy_load_notifications(policy.get(), base.get(), true);
  auto defaults = engine::OpenConfig(engine.get(), "default");
  ASSERT_NE(defaults, nullptr);
  weasel_policy_load_notifications(policy.get(), defaults.get(), true);
  weasel_engine_set_option(engine.get(), native_id, "ascii_mode", False);
  ASSERT_TRUE(engine::WithNotice(state.get(), policy.get(), engine.get(), false,
                                 true, [](const auto& notice) {
                                   EXPECT_EQ(notice.notice,
                                             WeaselNotice::Ascii);
                                   EXPECT_TRUE(notice.show);
                                   EXPECT_EQ(notice.timeout, 321);
                                   EXPECT_STREQ(notice.label, "Local");
                                 }));
  weasel_sessions_clear(registry.get(), engine.get());
}

// Compare the unchanged-schema fast path, including the historical temporary
// std::string construction. Mixed schema IDs also verify exact transitions.
TEST(Presentation, SchemaFastPathBenchmarkAndParity) {
  PresentationPtr state(weasel_presentation_new(), weasel_presentation_free);
  RegistryPtr registry(weasel_sessions_new(123), weasel_sessions_free);
  std::string last;
  const auto old = [&](const char* schema) {
    std::string id = schema ? schema : "";
    if (id == last)
      return WeaselSchemaChange::Unchanged;
    weasel_sessions_set_synced(registry.get(), 0, false);
    last = id;
    return id == ".default" ? WeaselSchemaChange::Selector
                            : WeaselSchemaChange::Reload;
  };
  const auto migrated = [&](const char* schema) {
    return weasel_presentation_observe_schema(state.get(), registry.get(), 0,
                                              schema);
  };
  for (auto schema : {"fixture", "fixture", ".default", ".default", "fixture",
                      static_cast<const char*>(nullptr), "",
                      "long_schema_identifier_not_sso"})
    EXPECT_EQ(migrated(schema), old(schema));
  constexpr int count = 1000000;
  const auto run = [&](auto&& call) {
    const auto begin = std::chrono::steady_clock::now();
    int sum = 0;
    for (int i = 0; i < count; ++i)
      sum += int(call(i % 256 == 0 ? "alternate" : "fixture"));
    EXPECT_EQ(sum, 2 * 2 * ((count + 255) / 256));
    return std::chrono::duration<double, std::nano>(
               std::chrono::steady_clock::now() - begin)
               .count() /
           count;
  };
  double a = 1e9, b = 1e9;
  for (int i = 0; i < 5; ++i) {
    a = std::min(a, run(old));
    b = std::min(b, run(migrated));
  }
  std::cout << "Schema transition (mostly unchanged): native " << a
            << " ns, Rust " << b << " ns per call\n";
}
}  // namespace
