-- The protocol tests require no librime or native UI libraries.
target("weasel-ipc-test")
  set_kind("phony")
  set_default(false)
  on_build(function(target)
    import("lib.detect.find_tool")
    import("windows_arch", {rootdir = path.join(os.projectdir(), "xmake", "windows")})
    local cargo = assert(find_tool("cargo"), "install Rust with rustup (Cargo is required)")
    local triple = windows_arch.rust_triple(target:arch())
    local profile = is_mode("debug") and "dev" or "release"
    os.execv(cargo.program, {
      "test", "--locked", "--manifest-path",
      path.join(os.projectdir(), "rust", "weasel-ipc", "Cargo.toml"),
      "--target", triple, "--target-dir", path.absolute(path.join(target:objectdir(), "ipc-cargo")),
      "--profile", profile, "--features", "native-server"
    }, {envs = table.join(target:toolchain("msvc"):runenvs(), {
      CARGO_ENCODED_RUSTFLAGS = "-Ctarget-feature=+crt-static"
    })})
  end)
target_end()

-- Debug C++ IPC tests use the same Rust transport without linking librime.
target("weasel_ipc_native")
  set_kind("static")
  set_default(false)
  on_build(function(target)
    import("rust-native", {alias = "rust_native", rootdir = path.join(os.projectdir(), "xmake", "rust")})
    rust_native.build(target, "weasel-ipc", "native-server")
  end)
target_end()

rule("weasel.link-rust-ipc")
  after_load(function(target)
    import("rust-native", {alias = "rust_native", rootdir = path.join(os.projectdir(), "xmake", "rust")})
    rust_native.link(target, "weasel_ipc_native")
  end)
rule_end()
