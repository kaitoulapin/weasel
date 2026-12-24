module;
#include <windows.h>
#include <rime_api.h>
#include <WeaselIPCData.h>
#include <WeaselStyleRust.h>

module weasel.engine.native;
import std;
import weasel.style.snapshot;

namespace {
// The old native preview/test entry point still receives a RimeConfig. The
// actual Server uses the typed Rust-owned configuration reader instead.
struct NativeReader {
  RimeApi* api;
  RimeConfig* config;
};

weasel::StyleConfigReader ReadNative(const NativeReader& context) {
  return {&context,
          [](const void* ptr, const char* key, char* buffer, size_t size) {
            const auto& ctx = *static_cast<const NativeReader*>(ptr);
            return !!ctx.api->config_get_string(ctx.config, key, buffer, size);
          },
          [](const void* ptr, const char* key, int* output) {
            const auto& ctx = *static_cast<const NativeReader*>(ptr);
            return !!ctx.api->config_get_int(ctx.config, key, output);
          },
          [](const void* ptr, const char* key, int* output) {
            const auto& ctx = *static_cast<const NativeReader*>(ptr);
            return !!ctx.api->config_get_bool(ctx.config, key, output);
          }};
}
}  // namespace

void LoadWeaselUIStyle(RimeConfig* config,
                       weasel::UIStyle& style,
                       bool initialize,
                       const std::string& theme) {
  const NativeReader reader{rime_get_api(), config};
  if (reader.api && config)
    weasel::style_data::resolve_ui_style(ReadNative(reader), style, initialize,
                                         theme, false);
}

bool LoadWeaselUIStyleColors(RimeConfig* config,
                             weasel::UIStyle& style,
                             const std::string& theme) {
  const NativeReader reader{rime_get_api(), config};
  return reader.api && config &&
         weasel::style_data::resolve_ui_style(ReadNative(reader), style, false,
                                              theme, true);
}
