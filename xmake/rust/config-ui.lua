rule("weasel.config-ui")
  on_build(function(target)
    import("lib.detect.find_tool")
    import("version", {rootdir = path.join(os.projectdir(), "xmake", "version")})
    local cargo = assert(find_tool("cargo"), "install Rust with rustup (Cargo is required)")
    import("windows_arch", {rootdir = path.join(os.projectdir(), "xmake", "windows")})
    local triple = windows_arch.rust_triple(target:arch())
    local profile = is_mode("debug") and "dev" or "release"
    local testing = target:name() == "weasel-config-ui-test"
    local buildtarget = testing and assert(target:dep("weasel-config-ui")) or target
    local cargo_dir = path.absolute(path.join(buildtarget:objectdir(), "config-ui-cargo"))
    local sdk = assert(buildtarget:pkg("weasel-librime-sdk"))
    local product
    for _, define in ipairs(version.defines(os.projectdir())) do
      product = product or define:match("^PRODUCT_VERSION=(.+)$")
    end
    local args = {
      testing and "test" or "build", "--locked", "--manifest-path",
      path.join(os.projectdir(), "weasel-rs", "weasel-config-ui", "Cargo.toml"),
      "--target", triple, "--target-dir", cargo_dir, "--profile", profile
    }
    if has_config("independent-rendering") then
      table.join2(args, {"--features", "weasel-config-ui/independent-rendering-settings"})
    elseif has_config("vello") then
      table.join2(args, {"--features", "weasel-config-ui/vello"})
    end
    if has_config("vello-gpu") then
      table.join2(args, {"--features", "weasel-config-ui/vello-gpu"})
    end
    if testing then
      -- Shared catalog and preview tests belong to core/platform, not
      -- the GPUI adapter. Keep the native updater feature out of GPUI.
      table.join2(args, {"-p", "weasel-config-ui", "-p", "weasel-core", "-p", "weasel-platform",
                         "--features", "weasel-core/localization"})
    end
    local envs = table.join(buildtarget:toolchain("msvc"):runenvs(), {
      CARGO_ENCODED_RUSTFLAGS = "-Ctarget-feature=+crt-static",
      LIBRIME_SYS_SDK_DIR = sdk:installdir(),
      WEASEL_BUILD_VERSION = assert(product, "missing Weasel product version")
    })
    os.execv(cargo.program, args, {envs = envs})
    if testing then
      -- Cargo unifies features for the selected packages. Testing updates in
      -- the GPUI invocation pulls native WinSparkle references into its link.
      -- The standalone worker fixture exercises an injected callback with no SDK.
      os.execv(cargo.program, {"test", "--locked", "--manifest-path",
        path.join(os.projectdir(), "weasel-rs", "weasel-platform", "Cargo.toml"),
        "--target", triple, "--target-dir", cargo_dir, "--profile", profile,
        "-p", "weasel-platform", "--features", "updates", "--lib", "updates::tests"},
        {envs = envs})
      -- Exercise the ordinary owned-process logging feature independently,
      -- including bounded rotation, queue saturation and state snapshots.
      os.execv(cargo.program, {"test", "--locked", "--manifest-path",
        path.join(os.projectdir(), "weasel-rs", "weasel-platform", "Cargo.toml"),
        "--target", triple, "--target-dir", cargo_dir, "--profile", profile,
        "-p", "weasel-platform", "--features", "logging,independent-presenter,renderer-supervisor", "--lib"},
        {envs = envs})
    else
      local built = path.join(cargo_dir, triple, profile == "dev" and "debug" or profile)
      local output = windows_arch.output_dir(os.projectdir(), target:arch())
      os.mkdir(output)
      os.cp(path.join(built, "weasel-config-ui.exe"), output)
      os.cp(path.join(built, "weasel_config_ui.pdb"), path.join(output, "weasel-config-ui.pdb"))
    end
  end)
rule_end()

-- The settings UI is part of the ordinary x64 and ARM64 builds.
target("weasel-config-ui")
  set_kind("phony")
  add_deps("rime-install")
  add_packages("weasel-librime-sdk")
  add_rules("weasel.stage-rime-runtime", "weasel.config-ui")
target_end()

target("weasel-config-ui-test")
  set_kind("phony")
  set_default(false)
  add_deps("weasel-config-ui")
  add_rules("weasel.config-ui")
target_end()