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
      path.join(os.projectdir(), "weasel-rs", "weasel-ipc", "Cargo.toml"),
      "--target", triple, "--target-dir", path.absolute(path.join(target:objectdir(), "ipc-cargo")),
      "--profile", profile, "--features", "native-server,native-client,ui-activation"
    }, {envs = table.join(target:toolchain("msvc"):runenvs(), {
      CARGO_ENCODED_RUSTFLAGS = "-Ctarget-feature=+crt-static"
    })})
  end)
target_end()
