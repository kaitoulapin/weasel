-- One Cargo static archive supplies the platform and core native exports.
target("weasel_native")
  set_kind("static")
  set_default(false)
  on_build(function(target)
    import("rust-native", {alias = "rust_native", rootdir = path.join(os.projectdir(), "xmake", "rust")})
    local features = has_config("independent-rendering") and "native-bridge,independent-presenter" or (has_config("vello") and "native-bridge,vello" or "native-bridge")
    if has_config("tsf-diagnostics") then features = features .. ",tsf-diagnostics" end
    rust_native.build(target, "weasel-platform", features)
  end)
target_end()

-- The C++ measurement oracle is linked only by the differential test.
target("weasel_native_layout_fixture")
  set_kind("static")
  set_default(false)
  on_build(function(target)
    import("rust-native", {alias = "rust_native", rootdir = path.join(os.projectdir(), "xmake", "rust")})
    local features = has_config("independent-rendering") and "native-layout-fixture,independent-presenter" or (has_config("vello") and "native-layout-fixture,vello" or "native-layout-fixture")
    if has_config("tsf-diagnostics") then features = features .. ",tsf-diagnostics" end
    rust_native.build(target, "weasel-platform", features)
  end)
target_end()

rule("weasel.link-rust-layout-fixture")
  after_load(function(target)
    import("rust-native", {alias = "rust_native", rootdir = path.join(os.projectdir(), "xmake", "rust")})
    rust_native.link(target, "weasel_native_layout_fixture")
  end)
rule_end()

rule("weasel.link-rust-native")
  after_load(function(target)
    import("rust-native", {alias = "rust_native", rootdir = path.join(os.projectdir(), "xmake", "rust")})
    rust_native.link(target, "weasel_native")
  end)
rule_end()
