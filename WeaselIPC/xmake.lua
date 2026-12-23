target("WeaselIPC")
  add_deps("weasel_common")
  set_kind("static")
  set_policy("build.optimization.lto", is_mode("release"))
  add_files("./*.cpp", "./*.cc")

