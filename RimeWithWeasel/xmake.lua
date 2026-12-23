target("RimeWithWeasel")
  add_defines("WIN32_LEAN_AND_MEAN")
  add_packages("weasel-librime-sdk", {includedirs = {}, sysincludedirs = {}, linkpath = true})
  add_rules("weasel.rime-sdk", "weasel.stage-rime-runtime")
  add_deps("weasel_common")
  set_kind("static")
  set_policy("build.optimization.lto", is_mode("release"))
  add_files("./*.cpp", "./*.cc")

