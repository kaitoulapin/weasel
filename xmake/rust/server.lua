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
      path.join(os.projectdir(), "weasel-rs", "weasel-server", "Cargo.toml"),
      "--target", windows_arch.rust_triple(target:arch()),
      "--target-dir", path.absolute(path.join(target:objectdir(), "server-cargo")),
      "--profile", is_mode("debug") and "dev" or "release", "--features", "native-host"
    }, {envs = table.join(target:toolchain("msvc"):runenvs(), {
      CARGO_ENCODED_RUSTFLAGS = "-Ctarget-feature=+crt-static"
    })})
  end)
target_end()

-- Build the fully Rust Windows executable through Cargo, using Xmake-owned
-- native SDKs, the same resource metadata and artifact version as the TIP.
target("WeaselServer")
  set_kind("phony")
  add_packages("weasel-winsparkle-sdk", "weasel-librime-sdk", "weasel-wil")
  add_deps("weasel-config", {inherit = false})
  on_build(function(target)
    import("lib.detect.find_tool")
    import("version", {rootdir = path.join(os.projectdir(), "xmake", "version")})
    import("windows_arch", {rootdir = path.join(os.projectdir(), "xmake", "windows")})
    local cargo = assert(find_tool("cargo"), "install Rust with rustup (Cargo is required)")
    local triple = windows_arch.rust_triple(target:arch())
    local profile = is_mode("debug") and "dev" or "release"
    local cargo_dir = path.absolute(path.join(target:objectdir(), "server-cargo"))
    local sdk = assert(target:pkg("weasel-librime-sdk"))
    local sparkle = assert(target:pkg("weasel-winsparkle-sdk"))
    local product
    for _, define in ipairs(version.defines(os.projectdir())) do
      product = product or define:match("^PRODUCT_VERSION=(.+)$")
    end
    local features = has_config("independent-rendering") and "desktop-host,independent-rendering" or
      (has_config("vello") and "desktop-host,vello" or "desktop-host")
    if has_config("tsf-diagnostics") then features = features .. ",weasel-platform/tsf-diagnostics" end
    os.execv(cargo.program, {"build", "--locked", "--manifest-path",
      path.join(os.projectdir(), "weasel-rs", "weasel-server", "Cargo.toml"),
      "--target", triple, "--target-dir", cargo_dir, "--profile", profile,
      "--features", features, "--bin", "WeaselServer"},
      {envs = table.join(target:toolchain("msvc"):runenvs(), {
        CARGO_ENCODED_RUSTFLAGS = "-Ctarget-feature=+crt-static",
        LIBRIME_SYS_SDK_DIR = sdk:installdir(),
        WEASEL_WINSPARKLE_SDK_DIR = sparkle:installdir(),
        WEASEL_BUILD_VERSION = assert(product)
      })})
    local built = path.join(cargo_dir, triple, profile == "dev" and "debug" or profile)
    local bindir = windows_arch.output_dir(os.projectdir(), target:arch())
    os.mkdir(bindir)
    os.cp(path.join(built, "WeaselServer.exe"), bindir)
    os.cp(path.join(built, "WeaselServer.pdb"), bindir)
    os.cp(path.join(sparkle:installdir(), "bin", "WinSparkle.dll"), bindir)
    os.cp(path.join(sparkle:installdir(), "share", "COPYING-WinSparkle*.txt"), bindir)
    os.cp(path.join(sdk:installdir(), "bin", "rime.dll"), bindir)
    local wil = assert(target:pkg("weasel-wil"))
    os.cp(path.join(wil:installdir(), "share", "COPYING-WIL.txt"), bindir)
  end)
target_end()
