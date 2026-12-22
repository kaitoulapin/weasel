-- A small native bridge links the actual candidate renderer. The Rust UI
-- loads it only while editing a theme, so Cargo-only tests still work.
target("WeaselThemePreview")
  set_kind("shared")
  set_default(false)
  set_basename("weasel-theme-preview")
  set_symbols("debug")
  add_files("$(projectdir)/WeaselThemePreview/*.cpp")
  add_deps("WeaselUI", "RimeWithWeasel", "weasel_core")
  add_packages("weasel-librime-sdk")
  add_rules("weasel.rime-sdk", "weasel.link-rust-style")
  add_links("gdi32", "comctl32", "d2d1", "dwrite", "dxgi", "d3d11", "dcomp", "windowscodecs", "Shlwapi", "dwmapi", "shcore")
  add_ldflags("/DEBUG /OPT:REF /OPT:ICF", {force = true})
target_end()

-- Experimental Windows x64 UI. Keep GPUI out of ordinary Weasel builds.
target("weasel-config-ui")
  set_kind("phony")
  set_default(false)
  add_deps("WeaselThemePreview")
  add_packages("weasel-librime-sdk")
  add_rules("weasel.stage-rime-runtime")
  on_build(function(target)
    import("lib.detect.find_tool")
    import("version", {rootdir = path.join(os.projectdir(), "xmake")})
    local cargo = assert(find_tool("cargo"), "install Rust with rustup (Cargo is required)")
    local triple = "x86_64-pc-windows-msvc"
    local profile = is_mode("debug") and "dev" or "release"
    local cargo_dir = path.absolute(path.join(target:objectdir(), "config-ui-cargo"))
    local sdk = assert(target:pkg("weasel-librime-sdk"))
    local product
    for _, define in ipairs(version.defines(os.projectdir())) do
      product = product or define:match("^PRODUCT_VERSION=(.+)$")
    end
    os.vrunv(cargo.program, {
      "build", "--locked", "--manifest-path",
      path.join(os.projectdir(), "rust", "weasel-config-ui", "Cargo.toml"),
      "--target", triple, "--target-dir", cargo_dir, "--profile", profile
    }, {envs = table.join(target:toolchain("msvc"):runenvs(), {
      CARGO_ENCODED_RUSTFLAGS = "-Ctarget-feature=+crt-static",
      LIBRIME_SYS_SDK_DIR = sdk:installdir(),
      WEASEL_BUILD_VERSION = assert(product, "missing Weasel product version")
    })})
    local built = path.join(cargo_dir, triple, profile == "dev" and "debug" or profile)
    local output = path.join(os.projectdir(), "output")
    os.mkdir(output)
    os.cp(path.join(built, "weasel-config-ui.exe"), output)
    local preview = assert(target:dep("WeaselThemePreview"))
    os.cp(preview:targetfile(), output)
    os.cp(assert(preview:symbolfile()), path.join(output, "weasel-theme-preview.pdb"))
  end)
target_end()
