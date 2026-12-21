-- 工作区的xmake.lua
set_project("weasel")

-- 定义全局变量
set_xmakever("2.9.4")
set_languages("c++17")

option("rust_style")
  set_default(true)
  set_showmenu(true)
  set_description("Build shared style parsing with the Rust MSVC toolchain")
option_end()
set_runtimes("MT")  -- 设置运行时库为静态链接，避免/MD与/MT冲突
add_defines("UNICODE", "_UNICODE")
add_defines("WINDOWS")
add_defines("MSVC")
add_rules("weasel.version")

add_includedirs("$(projectdir)/include")
-- Keep an existing staged Boost, otherwise use the same release as the legacy build.
local boost_root = os.getenv("BOOST_ROOT")
if boost_root and os.isdir(path.join(boost_root, "boost")) and os.isdir(path.join(boost_root, "stage", "lib")) then
  add_includedirs(boost_root)
  add_linkdirs(path.join(boost_root, "stage", "lib"))
else
  add_requires("boost 1.84.0", {system = false, configs = {
    filesystem = false, serialization = true, thread = true
  }})
  add_packages("boost")
  add_rules("weasel.boost-wide-serialization")
end

includes("xmake/packages.lua")
add_cxflags("/utf-8 /MP /O2 /Oi /Gm- /EHsc /MT /GS /Gy /fp:precise /Zc:wchar_t /Zc:forScope /Zc:inline /external:W3 /Gd /TP")
add_ldflags("/TLBID:1 /DYNAMICBASE /NXCOMPAT")

add_includedirs("$(projectdir)/include/wtl")

add_links("atls", "shell32", "advapi32", "gdi32", "user32", "uuid", "ole32")

includes("WeaselIPC", "WeaselUI", "WeaselTSF")

if is_arch("x64") or is_arch("x86") then
  if has_config("rust_style") then
    includes("xmake/rust-style.lua", "xmake/rust-deployer.lua", "xmake/deploy-cli.lua", "test/TestRustStyle", "test/TestRustDeployer")
  end
  includes("RimeWithWeasel", "WeaselIPCServer", "WeaselServer", "WeaselDeployer")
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
    local version = import("version", {rootdir = path.join(os.projectdir(), "xmake")})
    target:add("defines", version.defines(os.projectdir()))
  end)
rule_end()

rule("add_rcfiles")
  on_load(function(target)
    target:add("files", path.join(target:scriptdir(), "*.rc"))
  end)
rule_end()
