target("RimeWithWeasel")
  add_packages("weasel-librime-sdk", {includedirs = {}, sysincludedirs = {}, linkpath = true})
  add_rules("weasel.rime-sdk", "weasel.stage-rime-runtime")
  set_kind("static")
  add_deps("weasel_core")
  add_files("./*.cpp")

