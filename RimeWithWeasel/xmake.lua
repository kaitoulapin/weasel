target("RimeWithWeasel")
  add_packages("weasel-librime-sdk", {includedirs = {}, sysincludedirs = {}, linkpath = true})
  add_rules("weasel.rime-sdk", "weasel.stage-rime-runtime")
  set_kind("static")
  if has_config("rust_style") then
    add_deps("weasel_core")
    add_defines("WEASEL_RUST_STYLE", {public = true})
  end
  add_files("./*.cpp")
  add_rules("use_weaselconstants")

