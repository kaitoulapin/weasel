target("RimeWithWeasel")
  add_packages("weasel-librime-sdk", {includedirs = {}, sysincludedirs = {}, linkpath = true})
  add_rules("weasel.rime-sdk", "weasel.stage-rime-runtime")
  set_kind("static")
  add_files("./*.cpp")
  add_rules("use_weaselconstants")

