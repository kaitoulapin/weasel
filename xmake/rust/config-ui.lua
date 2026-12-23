-- The native bridge shares the real candidate renderer with the server.
-- Cargo links the native archives into the application; the bridge creates
-- windows and rendering resources only when the editor requests a preview.
target("weasel-config-ui-native")
  set_kind("static")
  set_policy("build.optimization.lto", is_mode("release"))
  set_default(false)
  set_basename("weasel_theme_preview")
  add_files("$(projectdir)/rust/weasel-config-ui/native/*.cpp")
  add_includedirs("$(projectdir)/rust/weasel-config-ui/native", {public = true})
  add_deps("WeaselUI", "RimeWithWeasel", "weasel_common")
  add_packages("weasel-librime-sdk")
  add_rules("weasel.rime-sdk")
  add_links("gdi32", "comctl32", "d2d1", "dwrite", "dxgi", "d3d11", "dcomp", "windowscodecs", "Shlwapi", "dwmapi", "shcore")
target_end()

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
    -- Cargo already links weasel-core as a Rust dependency of weasel-config.
    -- Do not add the separate C++ consumer's Rust staticlib a second time.
    local preview = assert(buildtarget:dep("weasel-config-ui-native"))
    local inputs = {}
    for _, dep in ipairs({preview, assert(preview:dep("WeaselUI")), assert(preview:dep("RimeWithWeasel")), assert(preview:dep("weasel_common"))}) do
      table.insert(inputs, "file=" .. path.absolute(dep:targetfile()))
    end
    local boost = buildtarget:pkg("boost")
    if boost then
      local libdir = path.join(boost:installdir(), "lib")
      table.insert(inputs, "dir=" .. path.absolute(libdir))
      -- Only the legacy wire-format codec still needs Boost. Don't pull in
      -- unrelated libraries left over in an existing package cache.
      for _, name in ipairs({"libboost_serialization.lib", "libboost_wserialization.lib"}) do
        local lib = path.join(libdir, name)
        assert(os.isfile(lib), "missing Boost serialization library: " .. lib)
        table.insert(inputs, "file=" .. path.absolute(lib))
      end
    elseif os.getenv("BOOST_ROOT") then
      table.insert(inputs, "dir=" .. path.absolute(path.join(os.getenv("BOOST_ROOT"), "stage", "lib")))
    end
    for _, lib in ipairs({"shell32", "advapi32", "gdi32", "user32", "uuid", "ole32",
        "comctl32", "d2d1", "dwrite", "dxgi", "d3d11", "dcomp", "windowscodecs", "Shlwapi", "dwmapi", "shcore", "runtimeobject"}) do
      table.insert(inputs, "system=" .. lib)
    end
    table.insert(inputs, "dir=" .. path.absolute(path.join(sdk:installdir(), "lib")))
    os.mkdir(cargo_dir)
    local manifest = path.join(cargo_dir, "preview-link-inputs.txt")
    local contents = table.concat(inputs, "\n") .. "\n"
    if not os.isfile(manifest) or io.readfile(manifest) ~= contents then
      io.writefile(manifest, contents)
    end
    local args = {
      testing and "test" or "build", "--locked", "--manifest-path",
      path.join(os.projectdir(), "rust", "weasel-config-ui", "Cargo.toml"),
      "--target", triple, "--target-dir", cargo_dir, "--profile", profile
    }
    if testing then
      -- Shared catalog tests belong to the core crate, not the GPUI adapter.
      table.join2(args, {"-p", "weasel-config-ui", "-p", "weasel-core",
                         "--features", "weasel-core/localization"})
    end
    os.execv(cargo.program, args, {envs = table.join(buildtarget:toolchain("msvc"):runenvs(), {
      CARGO_ENCODED_RUSTFLAGS = "-Ctarget-feature=+crt-static",
      LIBRIME_SYS_SDK_DIR = sdk:installdir(),
      WEASEL_BUILD_VERSION = assert(product, "missing Weasel product version"),
      WEASEL_PREVIEW_LINK_INPUTS = manifest
    })})
    if not testing then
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
  add_deps("weasel-config-ui-native", "rime-install")
  add_packages("weasel-librime-sdk")
  add_rules("weasel.stage-rime-runtime", "weasel.config-ui")
target_end()

target("weasel-config-ui-test")
  set_kind("phony")
  set_default(false)
  add_deps("weasel-config-ui")
  add_rules("weasel.config-ui")
target_end()