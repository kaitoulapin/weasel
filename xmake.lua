set_project("weasel")
option("tsf-diagnostics")
  set_default(false)
  set_description("Compile opt-in TSF ETW and candidate-coordinate diagnostics")
option_end()
option("tsf-analysis")
  set_default(false)
  set_description("Internal: compile TSF for static analysis without packaging or linking the Rust runtime")
option_end()
option("tests")
  set_default(true)
  set_description("Enable GoogleTest suites")
option_end()
option("independent-rendering")
  set_default(false)
  set_description("Build the experimental independent renderer and TIP presenter")
option_end()
option("vello")
  set_default(false)
  set_description("Build the experimental Vello renderer (D2D remains runtime default)")
option_end()
option("vello-gpu")
  set_default(false)
  set_description("Use Vello GPU sparse strips in standalone rendering and theme preview")
option_end()
set_xmakever("3.1.3")
set_languages("c++23")
set_runtimes("MT")
set_encodings("utf-8")
set_exceptions("cxx")
set_fpmodels("precise")
-- Generate debuggable native binaries in both modes. Embed debug information
-- in objects so static C++ archives also work when linked through Cargo.
set_symbols("debug", "embed")
if is_mode("debug") then
  set_optimize("none")
else
  set_optimize("fastest")
end

-- The installer and portable package both require Windows 10 1903.
add_defines("WINVER=0x0A00", "_WIN32_WINNT=0x0A00", "NTDDI_VERSION=0x0A000007")
add_defines("UNICODE", "_UNICODE")
add_defines("WINDOWS")
add_defines("MSVC")
add_rules("weasel.version")

add_includedirs("$(projectdir)/include")
add_rules("weasel.resources")
-- Boost is only an independent compatibility oracle for native tests.
if has_config("tests") then
  add_requires("boost 1.92.0", {system = false, configs = {
    cmake = true, filesystem = false, serialization = true, thread = false
  }})
end

includes("xmake/packages.lua", "xmake/version/sync-version.lua", "xmake/install/installer.lua", "xmake/install/portable.lua", "xmake/install/sign.lua", "xmake/lint/format.lua", "xmake/lint/tidy.lua", "xmake/lint/clippy.lua", "xmake/packages/plum.lua")
-- Keep MSVC-specific inline elimination explicit; the remaining switches
-- come from Xmake policies or compiler defaults.
add_cxflags("/Zc:inline")
includes("xmake/windows/compiler.lua")
add_rules("weasel.native-link")
add_packages("weasel-wil")

add_links("shell32", "advapi32", "gdi32", "user32", "uuid", "ole32")

includes("weasel-tsf")
if has_config("tests") then
  includes("test/test-common", "test/TestTsfLifecycle", "test/test-render", "test/test-server-runtime")
end
if is_arch("arm64") then
  includes("xmake/windows/arm64x.lua")
end

if is_arch("x64", "x86", "arm64") then
  includes("xmake/rust/rust-style.lua", "xmake/rust/engine.lua", "xmake/rust/config-cli.lua", "xmake/rust/ipc.lua", "xmake/rust/server.lua", "xmake/rust/clippy.lua", "xmake/rust/cxx.lua")
  if has_config("tests") then
    includes("test/TestRustStyle", "test/TestSystemTheme", "test/TestConfigMenu", "test/test-engine")
  end
  if has_config("tests") then
    includes("test/test-common/engine-fixture")
  end
  if is_mode("debug") or has_config("tests") then
    includes("test/test-common/ipc/legacy-server")
  end
end

if is_arch("x64", "arm64") then
  includes("xmake/rust/config-ui.lua", "xmake/rust/renderer.lua")
end

if is_mode("debug") then
  includes("test/TestWeaselIPC")
end
if has_config("tests") then
  includes("test/TestResponseParser")
end

rule("subcmd")
  on_load(function(target)
    target:add("ldflags", "/SUBSYSTEM:CONSOLE")
  end)
rule("subwin")
  on_load(function(target)
    target:add("ldflags", "/SUBSYSTEM:WINDOWS")
  end)

rule("weasel.version")
  on_load(function(target)
    local version = import("version", {rootdir = path.join(os.projectdir(), "xmake", "version")})
    target:add("defines", version.defines(os.projectdir()))
  end)
rule_end()

rule("add_rcfiles")
  on_load(function(target)
    target:add("files", path.join(target:scriptdir(), "*.rc"))
  end)
rule_end()


rule("weasel.resources")
  on_load(function(target)
    import("resources", {rootdir = path.join(os.projectdir(), "xmake", "resources")})
    target:add("includedirs", resources.generate(), path.join(os.projectdir(), "resource"))
  end)
  before_build(function(target)
    import("resources", {rootdir = path.join(os.projectdir(), "xmake", "resources")})
    resources.generate()
  end)
rule_end()
