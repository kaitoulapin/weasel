-- Link one Rust archive into the native host; the dispatch-only tests do
-- not depend on librime. Both use the actual shared IPC transport.
target("weasel_server")
  set_kind("static")
  set_default(false)
  add_packages("weasel-librime-sdk")
  on_build(function(target)
    import("rust-native", {alias = "rust_native", rootdir = path.join(os.projectdir(), "xmake", "rust")})
    rust_native.build(target, "weasel-server", "native-engine,desktop-host")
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
      path.join(os.projectdir(), "rust", "weasel-server", "Cargo.toml"),
      "--target", windows_arch.rust_triple(target:arch()),
      "--target-dir", path.absolute(path.join(target:objectdir(), "server-cargo")),
      "--profile", is_mode("debug") and "dev" or "release", "--features", "native-host"
    }, {envs = table.join(target:toolchain("msvc"):runenvs(), {
      CARGO_ENCODED_RUSTFLAGS = "-Ctarget-feature=+crt-static"
    })})
  end)
target_end()
