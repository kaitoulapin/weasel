-- Link one Rust archive into the native host; the dispatch-only tests do
-- not depend on librime. Both use the actual shared IPC transport.
target("weasel_server")
  set_kind("static")
  set_default(false)
  add_packages("weasel-librime-sdk")
  on_build(function(target)
    import("rust-native", {alias = "rust_native", rootdir = path.join(os.projectdir(), "xmake", "rust")})
    rust_native.build(target, "weasel-server", has_config("independent-rendering") and "native-engine,desktop-host,independent-rendering" or (has_config("vello") and "native-engine,desktop-host,vello" or "native-engine,desktop-host"))
  end)
target_end()

-- Separate archive for the independent Boost/Rust wire comparison.
if has_config("tests") then
  target("weasel_server_test_engine")
    set_kind("static")
    set_default(false)
    add_packages("weasel-librime-sdk")
    on_build(function(target)
      import("rust-native", {alias = "rust_native", rootdir = path.join(os.projectdir(), "xmake", "rust")})
      rust_native.build(target, "weasel-server", "test-archive")
    end)
  target_end()
end

rule("weasel.link-rust-server-test-engine")
  after_load(function(target)
    import("rust-native", {alias = "rust_native", rootdir = path.join(os.projectdir(), "xmake", "rust")})
    rust_native.link(target, "weasel_server_test_engine")
  end)
rule_end()

target("weasel_server_test_native")
  set_kind("static")
  set_default(false)
  on_build(function(target)
    import("rust-native", {alias = "rust_native", rootdir = path.join(os.projectdir(), "xmake", "rust")})
    rust_native.build(target, "weasel-server", "test-transport")
  end)
target_end()

rule("weasel.link-rust-server")
  after_load(function(target)
    import("rust-native", {alias = "rust_native", rootdir = path.join(os.projectdir(), "xmake", "rust")})
    rust_native.link(target, "weasel_server")
  end)
rule_end()

rule("weasel.link-rust-server-test")
  after_load(function(target)
    import("rust-native", {alias = "rust_native", rootdir = path.join(os.projectdir(), "xmake", "rust")})
    rust_native.link(target, "weasel_server_test_native")
  end)
rule_end()

target("weasel-server-test")
  set_kind("phony")
  set_default(false)
  on_build(function(target)
    import("lib.detect.find_tool")
    import("windows_arch", {rootdir = path.join(os.projectdir(), "xmake", "windows")})
    local cargo = assert(find_tool("cargo"), "install Rust with rustup (Cargo is required)")
    os.execv(cargo.program, {
      "test", "--locked", "--manifest-path",
      path.join(os.projectdir(), "weasel-rs", "weasel-server", "Cargo.toml"),
      "--target", windows_arch.rust_triple(target:arch()),
      "--target-dir", path.absolute(path.join(target:objectdir(), "server-cargo")),
      "--profile", is_mode("debug") and "dev" or "release", "--features", "native-host"
    }, {envs = table.join(target:toolchain("msvc"):runenvs(), {
      CARGO_ENCODED_RUSTFLAGS = "-Ctarget-feature=+crt-static"
    })})
  end)
target_end()

-- Final Windows executable: Rust entry point, generated PE resources and native renderer.
target("WeaselServer")
  add_packages("weasel-winsparkle-sdk")
  add_packages("weasel-librime-sdk", {includedirs = {}, sysincludedirs = {}, linkpath = true})
  add_rules("weasel.rime-sdk")
  add_deps("weasel-common")
  set_kind("binary")
  set_policy("build.optimization.lto", is_mode("release"))
  add_ldflags("/ENTRY:wWinMainCRTStartup", {force = true})
  add_deps("weasel_server")
  add_deps("weasel-config", {inherit = false})
  add_rules("weasel.link-rust-server")
  add_rules("weasel.cxx", {bridge = "desktop"})
  add_rules("weasel.server-resources", "subwin")
  add_links("imm32", "kernel32", "comctl32")
  add_deps("weasel-server-native")

  add_files("$(projectdir)/weasel-rs/weasel-server/weasel-server.manifest")
  if is_arch("x86") then
    add_ldflags("/LARGEADDRESSAWARE")
  end
  set_policy("windows.manifest.uac", "invoker")
  before_build(function(target)
    local target_dir = path.join(target:targetdir(), target:name())
    if not os.exists(target_dir) then
      os.mkdir(target_dir)
    end
    target:set("targetdir", target_dir)
  end)
  after_build(function(target)
    import("windows_arch", {rootdir = path.join(os.projectdir(), "xmake", "windows")})
    local bindir = windows_arch.output_dir(os.projectdir(), target:arch())
    local sparkle = target:pkg("weasel-winsparkle-sdk")
    os.mkdir(bindir)
    os.cp(path.join(sparkle:installdir(), "bin", "WinSparkle.dll"), bindir)
    os.cp(path.join(sparkle:installdir(), "share", "COPYING-WinSparkle*.txt"), bindir)
    local wil = assert(target:pkg("weasel-wil"))
    os.cp(path.join(wil:installdir(), "share", "COPYING-WIL.txt"), bindir)
    os.cp(path.join(target:targetdir(), "WeaselServer.exe"), bindir)
    os.cp(path.join(target:targetdir(), "WeaselServer.pdb"), bindir)
  end)
target_end()
