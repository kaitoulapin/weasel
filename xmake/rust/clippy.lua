-- Analyze the same native inputs and Cargo features as the production build.
target("weasel-rust-clippy")
  set_kind("phony")
  set_default(false)
  add_deps("weasel-config")
  if is_arch("x64", "arm64") then
    add_deps("weasel-config-ui")
  end
  on_build(function(target)
    import("lib.detect.find_tool")
    import("windows_arch", {rootdir = path.join(os.projectdir(), "xmake", "windows")})
    local cargo = assert(find_tool("cargo"), "install Rust with rustup (Cargo is required)")
    local cli = assert(target:dep("weasel-config"))
    local ui = target:dep("weasel-config-ui")
    local sdk = assert(cli:pkg("weasel-librime-sdk"))
    local cargo_dir = path.absolute(path.join(cli:objectdir(), "cli-cargo"))
    local envs = table.join(cli:toolchain("msvc"):runenvs(), {
      CARGO_ENCODED_RUSTFLAGS = "-Ctarget-feature=+crt-static",
      LIBRIME_SYS_SDK_DIR = sdk:installdir(),
      WEASEL_SETUP_LIB = path.absolute(assert(cli:dep("weasel-config-native")):targetfile())
    })
    local args = {
      "clippy", "--locked", "--workspace", "--all-features", "--all-targets",
      "--manifest-path", path.join(os.projectdir(), "weasel-rs", "Cargo.toml"),
      "--target", windows_arch.rust_triple(target:arch()),
      "--profile", is_mode("debug") and "dev" or "release"
    }
    if ui then
      cargo_dir = path.absolute(path.join(ui:objectdir(), "config-ui-cargo"))
      envs.WEASEL_PREVIEW_LINK_INPUTS = path.join(cargo_dir, "preview-link-inputs.txt")
    else
      table.join2(args, {"--exclude", "weasel-config-ui"})
    end
    table.join2(args, {"--target-dir", cargo_dir, "--", "-D", "warnings"})
    os.execv(cargo.program, args, {envs = envs})
  end)
target_end()
