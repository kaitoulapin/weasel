local function configure_deployer()
  add_packages("weasel-librime-sdk", {includedirs = {}, sysincludedirs = {}, linkpath = true})
  add_rules("weasel.rime-sdk")
  set_kind("binary")
  add_files("./*.cpp")
  if has_config("rust_style") then
    add_deps("weasel_core")
    add_rules("weasel.rust-deployer-exe", "weasel.link-rust-style")
    add_defines("WEASEL_RUST_DEPLOYER")
  end
  add_rules("add_rcfiles", "subcmd")
  add_links("imm32", "kernel32", "d2d1", "dwrite", "Shcore")
  if not has_config("rust_style") then
    add_deps("WeaselIPC")
  end
  add_deps("RimeWithWeasel", "WeaselUI")
  add_files("$(projectdir)/xmake/PerMonitorHighDPIAware.manifest")
  add_ldflags("/DEBUG /OPT:ICF /LARGEADDRESSAWARE /ERRORREPORT:QUEUE")
  before_build(function(target)
    local target_dir = path.join(target:targetdir(), target:name())
    if not os.exists(target_dir) then
      os.mkdir(target_dir)
    end
    target:set("targetdir", target_dir)
  end)
end

target("WeaselDeployer")
  configure_deployer()
  after_build(function(target)
    if is_arch("x86") then
      os.cp(path.join(target:targetdir(), "WeaselDeployer.exe"), "$(projectdir)/output/Win32")
      os.cp(path.join(target:targetdir(), "WeaselDeployer.pdb"), "$(projectdir)/output/Win32")
    else
      os.cp(path.join(target:targetdir(), "WeaselDeployer.exe"), "$(projectdir)/output")
      os.cp(path.join(target:targetdir(), "WeaselDeployer.pdb"), "$(projectdir)/output")
    end
  end)
target_end()

-- Uses the same native inputs and Cargo link as the production executable,
-- but exercises only the dialog thunk, never the real user profile.
if has_config("rust_style") then
  target("TestDeployerAtl")
    set_default(false)
    configure_deployer()
    add_defines("WEASEL_DEPLOYER_ATL_PROBE")
    after_build(function(target)
      local sdk = target:pkg("weasel-librime-sdk")
      os.cp(path.join(sdk:installdir(), "bin", "rime.dll"), target:targetdir())
    end)
  target_end()
end
