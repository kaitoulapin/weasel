if is_arch("x86", "x64", "arm64") then
  target("rime-install")
    set_kind("phony")
    set_default(false)
    on_build(function(target)
      local root = os.projectdir()
      import("plum_release", {rootdir = path.join(root, "xmake")})
      local arch = target:arch()
      local output = path.join(root, "output")
      if arch == "x86" then output = path.join(output, "Win32") end
      if arch == "arm64" then output = path.join(output, "ARM64") end
      plum_release.stage_one(path.join(root, "build", "installer-sources"), output, arch)
    end)
  target_end()
end