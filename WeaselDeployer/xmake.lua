target("WeaselDeployer")
  add_packages("weasel-librime-sdk", {includedirs = {}, sysincludedirs = {}, linkpath = true})
  add_rules("weasel.rime-sdk")
  set_kind("binary")
  add_files("./*.cpp")
  if has_config("rust_style") then
    add_deps("weasel_core")
    add_rules("weasel.rust-deployer-exe")
    add_defines("WEASEL_RUST_DEPLOYER")
  end
  add_rules("add_rcfiles", "subcmd")
  add_links("imm32", "kernel32", "d2d1", "dwrite", "Shcore")
  add_deps("WeaselIPC", "RimeWithWeasel", "WeaselUI")
  add_files("$(projectdir)/xmake/PerMonitorHighDPIAware.manifest")
  add_ldflags("/DEBUG /OPT:ICF /LARGEADDRESSAWARE /ERRORREPORT:QUEUE")
  before_build(function(target)
    local target_dir = path.join(target:targetdir(), target:name())
    if not os.exists(target_dir) then
      os.mkdir(target_dir)
    end
    target:set("targetdir", target_dir)
  end)
  after_build(function(target)
    if is_arch("x86") then
      os.cp(path.join(target:targetdir(), "WeaselDeployer.exe"), "$(projectdir)/output/Win32")
      os.cp(path.join(target:targetdir(), "WeaselDeployer.pdb"), "$(projectdir)/output/Win32")
    else
      os.cp(path.join(target:targetdir(), "WeaselDeployer.exe"), "$(projectdir)/output")
      os.cp(path.join(target:targetdir(), "WeaselDeployer.pdb"), "$(projectdir)/output")
    end
  end)
