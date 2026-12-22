if is_arch("x86", "x64", "arm64") then
  target("rime-install")
    set_kind("phony")
    set_default(false)
    on_build(function(target)
      local root = os.projectdir()
      import("plum_release", {rootdir = path.join(root, "xmake", "packages")})
      import("windows_arch", {rootdir = path.join(root, "xmake", "windows")})
      local arch = target:arch()
      local output = windows_arch.output_dir(root, arch)
      plum_release.stage_one(path.join(root, "build", "installer-sources"), output, arch)
    end)
  target_end()
end