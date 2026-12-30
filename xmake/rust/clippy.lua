-- Analyze the same native inputs and Cargo features as the production build.
target("weasel-rust-clippy")
  set_kind("phony")
  set_default(false)
  -- Clippy needs SDK headers/libraries, not already-linked applications.
  add_packages("weasel-librime-sdk", "weasel-winsparkle-sdk")
  on_build(function(target)
    import("lib.detect.find_tool")
    import("windows_arch", {rootdir = path.join(os.projectdir(), "xmake", "windows")})
    local cargo = assert(find_tool("cargo"), "install Rust with rustup (Cargo is required)")
    local sdk = assert(target:pkg("weasel-librime-sdk"))
    local cargo_dir = path.absolute(path.join(target:objectdir(), "clippy-cargo"))
    local envs = table.join(target:toolchain("msvc"):runenvs(), {
      CARGO_ENCODED_RUSTFLAGS = "-Ctarget-feature=+crt-static",
      LIBRIME_SYS_SDK_DIR = sdk:installdir(),
      WEASEL_WINSPARKLE_SDK_DIR = assert(target:pkg("weasel-winsparkle-sdk")):installdir()
    })
    local args = {
      "clippy", "--locked", "--workspace", "--all-features", "--all-targets",
      "--manifest-path", path.join(os.projectdir(), "weasel-rs", "Cargo.toml"),
      "--target", windows_arch.rust_triple(target:arch()),
      "--profile", is_mode("debug") and "dev" or "release"
    }
    if not is_arch("x64", "arm64") then
      table.join2(args, {"--exclude", "weasel-config-ui"})
    end
    table.join2(args, {"--target-dir", cargo_dir, "--", "-D", "warnings"})
    os.execv(cargo.program, args, {envs = envs})
  end)
target_end()
