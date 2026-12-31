includes("common", "ipc", "ui", "input")

target("weasel-tsf-state")
  set_kind("static")
  set_policy("build.optimization.lto", is_mode("release"))
  add_files("candidate/tsf_candidate_presentation.ccm", "candidate/pending_candidate.ccm",
            "composition/tsf_composition_lifetime.ccm", "composition/active_composition.ccm",
            "input/tsf_sink_subscription.ccm",
            "ipc/reconnect_state.ccm", {public = true})
target_end()

target("weasel-tsf")
  add_defines("WIN32_LEAN_AND_MEAN")
  add_deps("weasel-tsf-common", "weasel-tsf-state", "weasel-tsf-input")
  if has_config("tsf-analysis") then
    -- Analyze the same native implementation without building/linking a DLL.
    set_kind("static")
  else
    set_kind("shared")
  end
  add_files("*.cc", "com/*.cc", "composition/*.cc", "input/*.cc",
            "candidate/*.cc", "display_attribute/*.cc", "language_bar/*.cc",
            "diagnostics/*.cc", "com/*.ccm", "display_attribute/*.ccm",
            "*.ccm", "candidate/candidate_list.ccm", "language_bar/language_bar.ccm",
            "input/compartment.ccm", "composition/edit_session.ccm")
  remove_files("input/key_event.cc")
  if has_config("tsf-diagnostics") then
    add_defines("WEASEL_TSF_DIAGNOSTICS")
  else
    remove_files("diagnostics/composition_trace.cc")
  end
  add_deps("weasel-tsf-ipc", "weasel-tsf-ui")
  if not has_config("tsf-analysis") then
    add_files("weasel_tsf.def")
    add_rules("add_rcfiles")
    add_deps("weasel_native")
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
  end
