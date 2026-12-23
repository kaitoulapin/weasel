set_project("weasel")
option("tests")
  set_default(true)
  set_description("Enable GoogleTest suites")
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
-- Use an explicit Boost override when provided, otherwise use Xrepo.
local boost_root = os.getenv("BOOST_ROOT")
if boost_root and boost_root ~= "" and os.isdir(path.join(boost_root, "boost")) and os.isdir(path.join(boost_root, "stage", "lib")) then
  add_includedirs(boost_root)
  add_linkdirs(path.join(boost_root, "stage", "lib"))
else
  add_requires("boost 1.92.0", {system = false, configs = {
    cmake = true, filesystem = false, serialization = true, thread = false
  }})
  add_packages("boost")
end

includes("xmake/packages.lua", "xmake/version/sync-version.lua", "xmake/install/installer.lua", "xmake/install/portable.lua", "xmake/lint/format.lua", "xmake/packages/plum.lua")
-- Keep MSVC-specific inline elimination explicit; the remaining switches
-- come from Xmake policies or compiler defaults.
add_cxflags("/Zc:inline")
includes("xmake/windows/compiler.lua")
add_rules("weasel.native-link")
add_packages("weasel-wil")

add_links("shell32", "advapi32", "gdi32", "user32", "uuid", "ole32")

includes("weasel_common", "WeaselIPC", "WeaselUI", "WeaselTSF")
if has_config("tests") then
  includes("test/test_common", "test/TestTsfLifecycle")
end
if is_arch("arm64") then
  includes("xmake/windows/arm64x.lua")
end

if is_arch("x64", "x86", "arm64") then
  includes("xmake/rust/rust-style.lua", "xmake/rust/engine.lua", "xmake/rust/config-cli.lua")
  if has_config("tests") then
    includes("test/TestRustStyle", "test/TestSystemTheme", "test/TestConfigMenu", "test/test_engine")
  end
  includes("RimeWithWeasel", "WeaselIPCServer", "WeaselServer")
end

if is_arch("x64", "arm64") then
  includes("xmake/rust/config-ui.lua")
  if has_config("tests") then
    includes("test/TestThemePreview")
  end
end

if is_mode("debug") then
  includes("test/TestWeaselIPC")
  if has_config("tests") then
    includes("test/TestResponseParser")
  end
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
