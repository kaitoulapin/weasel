target("TestConfigMenu")
  add_deps("weasel_common")
  set_kind("binary")
  set_policy("build.optimization.lto", is_mode("release"))
  set_default(false)
  add_files("./*.cpp")
  add_deps("WeaselServer", "WeaselTSF", {inherit = false})
  add_deps("weasel_core")
  add_rules("weasel.link-rust-style")
  if is_arch("x86") then
    set_runargs("$(projectdir)/output/Win32/WeaselServer.exe", "$(projectdir)/output/weasel.dll")
  elseif is_arch("arm64") then
    set_runargs("$(projectdir)/output/ARM64/WeaselServer.exe", "$(projectdir)/output/weaselARM64.dll")
  else
    set_runargs("$(projectdir)/output/WeaselServer.exe", "$(projectdir)/output/weaselx64.dll")
  end
target_end()