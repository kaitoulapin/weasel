target("TestConfigMenu")
  set_kind("binary")
  set_default(false)
  add_files("./*.cpp")
  add_deps("WeaselServer", "WeaselTSF", {inherit = false})
  if is_arch("x86") then
    set_runargs("$(projectdir)/output/Win32/WeaselServer.exe", "$(projectdir)/output/weasel.dll")
  else
    set_runargs("$(projectdir)/output/WeaselServer.exe", "$(projectdir)/output/weaselx64.dll")
  end
target_end()