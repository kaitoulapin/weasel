target("WeaselTSF")
  add_defines("WIN32_LEAN_AND_MEAN")
  add_deps("weasel-common")
  set_kind("shared")
  add_files("./*.cpp", "WeaselTSF.def")
  if has_config("tsf-diagnostics") then
    add_defines("WEASEL_TSF_DIAGNOSTICS")
  else
    remove_files("CompositionTrace.cpp")
  end
  add_rules("add_rcfiles")
  add_deps("WeaselIPC", "WeaselUI", "weasel_native")
  add_rules("weasel.link-rust-native")
  add_links("oleaut32")
  local fname = ''
  if is_arch("x86") then
    fname = "weasel.dll"
  elseif is_arch("x64") then
    fname = "weaselx64.dll"
  elseif is_arch("arm") then
    fname = "weaselARM.dll"
  elseif is_arch("arm64") then
    fname = "weaselARM64.dll"
  end
  set_filename(fname)

  add_files("$(projectdir)/xmake/windows/PerMonitorHighDPIAware.manifest")
  -- TSF itself stays non-LTO; Xmake inherits LTCG from the IPC/UI archives.
  before_build(function(target)
    local target_dir = path.join(target:targetdir(), target:name())
    if not os.exists(target_dir) then
      os.mkdir(target_dir)
    end
    target:set("targetdir", target_dir)
  end)

  after_build(function(target)
    os.cp(path.join(target:targetdir(), "weasel*.dll"), "$(projectdir)/output")
    os.cp(path.join(target:targetdir(), "weasel*.pdb"), "$(projectdir)/output")
  end)
