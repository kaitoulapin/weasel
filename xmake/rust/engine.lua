-- Test the Rust engine directly; production links it through weasel_server.
target("weasel-engine-test")
  set_kind("phony")
  set_default(false)
  add_packages("weasel-librime-sdk")
  on_build(function(target)
    import("lib.detect.find_tool")
    import("windows_arch", {rootdir = path.join(os.projectdir(), "xmake", "windows")})
    local cargo = assert(find_tool("cargo"), "install Rust with rustup (Cargo is required)")
    local sdk = assert(target:pkg("weasel-librime-sdk"))
    os.execv(cargo.program, {
      "test", "--locked", "--lib", "--manifest-path",
      path.join(os.projectdir(), "weasel-rs", "weasel-engine", "Cargo.toml"),
      "--target", windows_arch.rust_triple(target:arch()),
      "--target-dir", path.absolute(path.join(target:objectdir(), "engine-cargo")),
      "--profile", is_mode("debug") and "dev" or "release"
    }, {envs = table.join(target:toolchain("msvc"):runenvs(), {
      CARGO_ENCODED_RUSTFLAGS = "-Ctarget-feature=+crt-static",
      LIBRIME_SYS_SDK_DIR = sdk:installdir()
    })})
  end)
target_end()
