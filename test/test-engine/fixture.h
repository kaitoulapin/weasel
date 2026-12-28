#pragma once
#include <gtest/gtest.h>
#include <windows.h>
#include <filesystem>
#include <fstream>
#include <string>

namespace weasel::test {
inline std::string Utf8(const std::filesystem::path& path) {
  const auto text = path.u8string();
  return {text.begin(), text.end()};
}

class EngineFixture : public testing::Test {
 protected:
  void SetUp() override {
    // The test's entire runtime is disposable and never touches the live IME.
    const auto suffix = std::to_wstring(GetCurrentProcessId()) + L"-" +
                        std::to_wstring(GetTickCount64());
    root =
        std::filesystem::temp_directory_path() / (L"weasel-engine-" + suffix);
    std::filesystem::create_directories(root / "shared");
    std::filesystem::create_directories(root / "user");
    std::filesystem::create_directories(root / "log");
    std::ofstream(root / "shared/default.yaml") << R"yaml(config_version: '1.0'
schema_list:
  - schema: fixture
menu:
  page_size: 3
fixture:
  enabled: true
  number: -42
  text: "fixture value long enough"
  empty: ""
  empty_map: {}
  nested:
    alpha: true
    beta: false
  items: [one, two]
app_options:
  EXAMPLE.EXE:
    ascii_mode: true
    inline_preedit: false
show_notifications: [ascii_mode, schema]
style:
  font_face: 'Segoe UI'
  font_point: 17
  inline_preedit: true
  color_scheme: test
preset_color_schemes:
  test:
    color_format: rgba
    back_color: '#12345678'
    text_color: '#112233'
ascii_composer:
  switch_key:
    Shift_L: noop
)yaml";
    std::ofstream(root / "shared/fixture.schema.yaml") << R"yaml(schema:
  schema_id: fixture
  zhung_icon: native.ico
  ascii_icon: ascii.ico
  half_icon: half.ico
  name: Fixture
  version: '1.0'
switches:
  - name: ascii_mode
    reset: 0
    states: [Local, ASCII]
  - name: vim_mode
    reset: 1
engine:
  processors: [ascii_composer, speller, selector, navigator, express_editor]
  segmentors: [ascii_segmentor, abc_segmentor, fallback_segmentor]
  translators: [table_translator]
speller:
  alphabet: abcdefghijklmnopqrstuvwxyz
translator:
  dictionary: fixture
  enable_user_dict: false
  enable_sentence: true
style:
  inline_preedit: true
  color_scheme: schema_light
  color_scheme_dark: global_dark
preset_color_schemes:
  schema_light:
    back_color: '0x987654'
show_notifications: false
menu:
  page_size: 3
)yaml";
    std::ofstream(root / "shared/fixture.dict.yaml") << R"yaml(---
name: fixture
version: '1.0'
sort: by_weight
...
一	yi	10
衣	yi	9
医	yi	8
依	yi	7
伊	yi	6
移	yi	5
意	yi	4
你	ni	10
好	hao	10
📖	shujia	10
啊	a	10
𠀀	zzhan	10
☀️	zzvs	10
☀︎	zztext	10
👩‍💻	zzzwj	10
👍🏽	zzskin	10
🇨🇳	zzflag	10
1️⃣	zzkey	10
é	zzcomb	10
葛󠄀	zzivs	10
)yaml";
  }

  void TearDown() override {
    std::error_code error;
    if (!root.empty())
      std::filesystem::remove_all(root, error);
  }

  std::filesystem::path root;
};

}  // namespace weasel::test
