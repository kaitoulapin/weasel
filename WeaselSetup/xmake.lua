target("WeaselSetup")
  set_kind("binary")
  set_policy("build.optimization.lto", is_mode("release"))
  add_files("./*.cpp")
  add_rules("add_rcfiles", "subwin")
  add_links("imm32", "kernel32")

  set_policy("windows.manifest.uac", "invoker")
  add_files("$(projectdir)/xmake/windows/PerMonitorHighDPIAware.manifest")
  if is_arch("x86") then
    add_ldflags("/LARGEADDRESSAWARE")
  end

  before_build(function(target)
    local target_dir = path.join(target:targetdir(), target:name())
    if not os.exists(target_dir) then
      os.mkdir(target_dir)
    end
    target:set("targetdir", target_dir)
  end)

  after_build(function(target)
      os.cp("$(projectdir)/WeaselSetup/WeaselLanguageProfile.ps1", target:targetdir())
      os.cp("$(projectdir)/WeaselSetup/WeaselLanguageProfile.ps1", "$(projectdir)/output")
      os.cp(path.join(target:targetdir(), "WeaselSetup.exe"), "$(projectdir)/output")
      os.cp(path.join(target:targetdir(), "WeaselSetup.pdb"), "$(projectdir)/output")
  end)
