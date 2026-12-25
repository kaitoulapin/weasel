-- First-stage standalone renderer. Deliberately not added to installer payload
-- until the production TIP presentation adapter is complete.
target("weasel-renderer")
  set_kind("phony")
  set_default(false)
  on_build(function(target)
    import("lib.detect.find_tool")
    import("windows_arch", {rootdir = path.join(os.projectdir(), "xmake", "windows")})
    local cargo = assert(find_tool("cargo"), "install Rust with rustup")
    local triple = windows_arch.rust_triple(target:arch())
    local profile = is_mode("debug") and "dev" or "release"
    local cargo_dir = path.absolute(path.join(target:objectdir(), "renderer-cargo"))
    local args = {"build", "--locked", "--manifest-path",
      path.join(os.projectdir(), "weasel-rs", "weasel-renderer", "Cargo.toml"),
      "--target", triple, "--target-dir", cargo_dir, "--profile", profile
    }
    if has_config("vello-gpu") then table.join2(args, {"--features", "vello-gpu"}) end
    os.execv(cargo.program, args, {envs = table.join(target:toolchain("msvc"):runenvs(), {
      CARGO_ENCODED_RUSTFLAGS = "-Ctarget-feature=+crt-static"
    })})
    local built = path.join(cargo_dir, triple, profile == "dev" and "debug" or profile)
    local stage = path.join(os.projectdir(), "build", "renderer-stage", target:arch())
    os.mkdir(stage)
    os.cp(path.join(built, "weasel-renderer.exe"), stage)
    os.cp(path.join(built, "weasel_renderer.pdb"), stage)
  end)
target_end()
