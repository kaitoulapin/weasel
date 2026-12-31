target("test-config-menu")
  add_deps("weasel-tsf-common")
  set_kind("binary")
  set_policy("build.optimization.lto", is_mode("release"))
  set_default(false)
  add_packages("gtest")
  add_files("./*.cc")
  add_deps("weasel-tsf", {inherit = false})
  add_deps("weasel_native")
  add_rules("weasel.link-rust-native")
  local tsf = path.join(os.projectdir(), "output/weaselx64.dll")
  if is_arch("x86") then
    tsf = path.join(os.projectdir(), "output/weasel.dll")
  elseif is_arch("arm64") then
    tsf = path.join(os.projectdir(), "output/weaselARM64.dll")
  end
  set_runargs(tsf)
  add_tests("native", {group = "native", runargs = {tsf}})
target_end()
