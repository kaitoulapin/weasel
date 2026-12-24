target("WeaselIPCServer")
  add_defines("WIN32_LEAN_AND_MEAN")
  add_deps("weasel_common", "WeaselIPC")
  set_kind("static")
  add_rules("weasel.cxx", {bridge = "server"})
  set_policy("build.optimization.lto", is_mode("release"))
  add_files("./*.ccm", {public = true})
  add_files("./*.cc")

