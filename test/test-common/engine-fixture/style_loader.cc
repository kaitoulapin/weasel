module;
#include <windows.h>
#include <rime_api.h>
#include <ipc/model.h>
#include <common/style_config_reader.h>

module weasel.engine.native;
import std;
import weasel.style.snapshot;

namespace {
// The old native preview/test entry point still receives a RimeConfig. The
// actual Server uses the typed Rust-owned configuration reader instead.
struct native_reader {
  RimeApi* api;
  RimeConfig* config;
};

weasel::style_config_reader read_native(const native_reader& context) {
  return {&context,
          [](const void* ptr, const char* key) -> std::optional<std::string> {
            const auto& ctx = *static_cast<const native_reader*>(ptr);
            const auto* value = ctx.api->config_get_cstring(ctx.config, key);
            if (!value)
              return std::nullopt;
            return std::string(value);
          },
          [](const void* ptr, const char* key, int* output) {
            const auto& ctx = *static_cast<const native_reader*>(ptr);
            return !!ctx.api->config_get_int(ctx.config, key, output);
          },
          [](const void* ptr, const char* key, int* output) {
            const auto& ctx = *static_cast<const native_reader*>(ptr);
            return !!ctx.api->config_get_bool(ctx.config, key, output);
          }};
}
}  // namespace

bool load_ui_style(RimeConfig* config,
                   weasel::ui_style& style,
                   bool initialize,
                   const std::string& theme,
                   style_load_scope scope) {
  const native_reader reader{rime_get_api(), config};
  return reader.api && config &&
         weasel::style_data::resolve_ui_style(
             read_native(reader), style, initialize, theme,
             scope == style_load_scope::colors_only);
}
