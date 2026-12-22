-- 工作区的xmake.lua
set_project("weasel")

-- 定义全局变量
set_xmakever("3.1.3")
set_languages("c++17")

set_runtimes("MT")  -- 设置运行时库为静态链接，避免/MD与/MT冲突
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
  add_requires("boost 1.84.0", {system = false, configs = {
    filesystem = false, serialization = true, thread = true
  }})
  add_packages("boost")
  add_rules("weasel.boost-wide-serialization")
end

includes("xmake/packages.lua", "xmake/version/sync-version.lua", "xmake/install/installer.lua", "xmake/lint/format.lua", "xmake/packages/plum.lua")
add_cxflags("/utf-8 /MP /O2 /Oi /Gm- /EHsc /MT /GS /Gy /fp:precise /Zc:wchar_t /Zc:forScope /Zc:inline /external:W3 /Gd /TP")
add_ldflags("/TLBID:1 /DYNAMICBASE /NXCOMPAT")

add_includedirs("$(projectdir)/include/wtl")

add_links("atls", "shell32", "advapi32", "gdi32", "user32", "uuid", "ole32")

includes("WeaselIPC", "WeaselUI", "WeaselTSF")
if is_arch("arm64") then
  includes("xmake/windows/arm64x.lua")
end

if is_arch("x64", "x86", "arm64") then
  includes("xmake/rust/rust-style.lua", "xmake/rust/config-cli.lua",
           "test/TestRustStyle", "test/TestSystemTheme", "test/TestConfigMenu")
  includes("RimeWithWeasel", "WeaselIPCServer", "WeaselServer")
end

if is_arch("x64", "arm64") then
  includes("xmake/rust/config-ui.lua", "test/TestThemePreview")
end

if is_arch("x86") then
  includes("WeaselSetup")
end

if is_mode("debug") then
  includes("test/TestWeaselIPC")
  includes("test/TestResponseParser")
else
  add_cxflags("/GL")
  add_ldflags("/LTCG /INCREMENTAL:NO", {force = true})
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
