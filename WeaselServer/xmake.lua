target("WeaselServer")
  add_packages("weasel-winsparkle-sdk")
  add_packages("weasel-librime-sdk", {includedirs = {}, sysincludedirs = {}, linkpath = true})
  add_rules("weasel.rime-sdk")
  set_kind("binary")
  add_files("./*.cpp")
  add_deps("weasel_core")
  add_deps("weasel-config", {inherit = false})
  add_rules("weasel.link-rust-style")
  add_rules("add_rcfiles", "subwin")
  add_links("imm32", "kernel32")
  add_deps("WeaselUI", "WeaselIPC", "RimeWithWeasel", "WeaselIPCServer")

  add_files("$(projectdir)/xmake/PerMonitorHighDPIAware.manifest")
  add_ldflags("/DEBUG /OPT:REF /OPT:ICF /LARGEADDRESSAWARE /ERRORREPORT:QUEUE")
  set_policy("windows.manifest.uac", "invoker")
  before_build(function(target)
    local target_dir = path.join(target:targetdir(), target:name())
    if not os.exists(target_dir) then
      os.mkdir(target_dir)
    end
    target:set("targetdir", target_dir)
  end)
  after_build(function(target)
    local output = path.join(os.projectdir(), "output")
    local bindir = is_arch("x86") and path.join(output, "Win32") or output
    local sparkle = target:pkg("weasel-winsparkle-sdk")
    os.mkdir(bindir)
    os.cp(path.join(sparkle:installdir(), "bin", "WinSparkle.dll"), bindir)
    if is_arch("x64") then
      os.cp(path.join(sparkle:installdir(), "share", "COPYING-WinSparkle*.txt"), output)
    end
    if is_arch("x86") then
      os.cp(path.join(target:targetdir(), "WeaselServer.exe"), "$(projectdir)/output/Win32")
      os.cp(path.join(target:targetdir(), "WeaselServer.pdb"), "$(projectdir)/output/Win32")
    else
      os.cp(path.join(target:targetdir(), "WeaselServer.exe"), "$(projectdir)/output")
      os.cp(path.join(target:targetdir(), "WeaselServer.pdb"), "$(projectdir)/output")
    end
  end)

