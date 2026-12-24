-- Native TSF registration is private to the CLI, not a separate executable.
target("weasel-config-native")
  set_kind("static")
  set_default(false)
  add_rules("weasel.cxx", {bridge = "setup"})
  add_includedirs("$(projectdir)/weasel-rs-native/config")
  add_files("$(projectdir)/weasel-rs-native/config/setup.cc",
            "$(projectdir)/weasel-rs-native/config/portable.cc")
  -- Rust's linker consumes ordinary COFF objects, not MSVC LTCG objects.
  set_policy("build.optimization.lto", false)
  -- This static archive imports std without declaring a module interface.
  set_policy("build.c++.modules", true)
target_end()

-- Cargo CLI with a private native archive for TSF registration.
-- No ATL, WTL or Boost is needed by the registration code.
rule("weasel.config-cli")
  on_build(function(target)
    import("lib.detect.find_tool")
    import("version", {rootdir = path.join(os.projectdir(), "xmake", "version")})
    local cargo = assert(find_tool("cargo"), "install Rust with rustup (Cargo is required)")
    import("windows_arch", {rootdir = path.join(os.projectdir(), "xmake", "windows")})
    local triple = windows_arch.rust_triple(target:arch())
    local profile = is_mode("debug") and "dev" or "release"
    local testing = target:name() == "weasel-config-test"
    local buildtarget = testing and assert(target:dep("weasel-config")) or target
    local cargo_dir = path.absolute(path.join(buildtarget:objectdir(), "cli-cargo"))
    local sdk = buildtarget:pkg("weasel-librime-sdk")
    local product
    for _, define in ipairs(version.defines(os.projectdir())) do
      product = product or define:match("^PRODUCT_VERSION=(.+)$")
    end
    local args = {
      testing and "test" or "build", "--locked", "--manifest-path",
      path.join(os.projectdir(), "weasel-rs", "weasel-config", "Cargo.toml"),
      "--target", triple, "--target-dir", cargo_dir, "--profile", profile,
      "--features", "deploy-cli", "--bin", "weasel-config"
    }
    if testing then
      table.join2(args, {"--lib", "-p", "weasel-config", "-p", "weasel-platform"})
    end
    os.execv(cargo.program, args, {envs = table.join(buildtarget:toolchain("msvc"):runenvs(), {
      CARGO_ENCODED_RUSTFLAGS = "-Ctarget-feature=+crt-static",
      LIBRIME_SYS_SDK_DIR = sdk:installdir(),
      WEASEL_BUILD_VERSION = assert(product, "missing Weasel product version"),
      WEASEL_SETUP_LIB = path.absolute(assert(buildtarget:dep("weasel-config-native")):targetfile())
    })})
    if testing then return end
    local built = path.join(cargo_dir, triple, profile == "dev" and "debug" or profile)
    local bindir = windows_arch.output_dir(os.projectdir(), target:arch())
    os.mkdir(bindir)
    os.cp(path.join(built, "weasel-config.exe"), bindir)
    os.cp(path.join(built, "weasel_config.pdb"), path.join(bindir, "weasel-config.pdb"))
    os.cp(path.join(sdk:installdir(), "bin", "rime.dll"), bindir)
  end)
rule_end()

target("weasel-config")
  set_kind("phony")
  add_deps("weasel-config-native")
  add_packages("weasel-librime-sdk")
  add_rules("weasel.config-cli")
target_end()

target("weasel-config-test")
  set_kind("phony")
  set_default(false)
  add_deps("weasel-config", "weasel-ipc-test", "weasel-server-test", "weasel-engine-test")
  add_rules("weasel.config-cli")
target_end()
