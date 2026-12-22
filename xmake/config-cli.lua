-- A Cargo-only executable. Unlike the Windows GUI, this target never
-- links native Weasel objects, ATL, WTL or Boost.
target("weasel-config")
  set_kind("phony")
  add_packages("weasel-librime-sdk")
  on_build(function(target)
    import("lib.detect.find_tool")
    import("version", {rootdir = path.join(os.projectdir(), "xmake")})
    local cargo = assert(find_tool("cargo"), "install Rust with rustup (Cargo is required)")
    local triple = is_arch("x86") and "i686-pc-windows-msvc" or "x86_64-pc-windows-msvc"
    local profile = is_mode("debug") and "dev" or "release"
    local cargo_dir = path.absolute(path.join(target:objectdir(), "cli-cargo"))
    local sdk = target:pkg("weasel-librime-sdk")
    local product
    for _, define in ipairs(version.defines(os.projectdir())) do
      product = product or define:match("^PRODUCT_VERSION=(.+)$")
    end
    os.vrunv(cargo.program, {
      "build", "--locked", "--manifest-path",
      path.join(os.projectdir(), "rust", "weasel-config", "Cargo.toml"),
      "--target", triple, "--target-dir", cargo_dir, "--profile", profile,
      "--features", "deploy-cli", "--bin", "weasel-config"
    }, {envs = table.join(target:toolchain("msvc"):runenvs(), {
      CARGO_ENCODED_RUSTFLAGS = "-Ctarget-feature=+crt-static",
      LIBRIME_SYS_SDK_DIR = sdk:installdir(),
      WEASEL_BUILD_VERSION = assert(product, "missing Weasel product version")
    })})
    local built = path.join(cargo_dir, triple, profile == "dev" and "debug" or profile)
    local output = path.join(os.projectdir(), "output")
    local bindir = is_arch("x86") and path.join(output, "Win32") or output
    os.mkdir(bindir)
    os.cp(path.join(built, "weasel-config.exe"), bindir)
    os.cp(path.join(built, "weasel_config.pdb"), path.join(bindir, "weasel-config.pdb"))
    os.cp(path.join(sdk:installdir(), "bin", "rime.dll"), bindir)
  end)
target_end()
