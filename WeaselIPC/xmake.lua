target("WeaselIPC")
  add_defines("WIN32_LEAN_AND_MEAN")
  add_deps("weasel_common")
  set_kind("static")
  set_policy("build.optimization.lto", is_mode("release"))
  add_files("./*.cpp", "./*.cc")

