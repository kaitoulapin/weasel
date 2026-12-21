-- Experimental Windows x64 UI. Keep GPUI out of ordinary Weasel builds.
target("weasel-config-ui")
  set_kind("phony")
  set_default(false)
  add_deps("weasel-config")
  on_build(function(target)
    import("lib.detect.find_tool")
    local cargo = assert(find_tool("cargo"), "install Rust with rustup (Cargo is required)")
    local triple = "x86_64-pc-windows-msvc"
    local profile = is_mode("debug") and "dev" or "release"
    local cargo_dir = path.absolute(path.join(target:objectdir(), "config-ui-cargo"))
    os.vrunv(cargo.program, {
      "build", "--locked", "--manifest-path",
      path.join(os.projectdir(), "rust", "weasel-config-ui", "Cargo.toml"),
      "--target", triple, "--target-dir", cargo_dir, "--profile", profile
    }, {envs = table.join(target:toolchain("msvc"):runenvs(), {
      CARGO_ENCODED_RUSTFLAGS = "-Ctarget-feature=+crt-static"
    })})
    local built = path.join(cargo_dir, triple, profile == "dev" and "debug" or profile)
    os.cp(path.join(built, "weasel-config-ui.exe"), path.join(os.projectdir(), "output"))
  end)
target_end()
