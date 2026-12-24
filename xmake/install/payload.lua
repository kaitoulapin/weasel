-- Shared Release binaries and pinned input data for both distribution formats.
function build(root)
  import("librime_head", {rootdir = path.join(root, "xmake", "packages")})
  local revision = librime_head.resolve()
  print("Building with Rabbit librime " .. revision)
  local function xmake(args)
    os.execv(os.programfile(), args, {curdir = root, envs = {WEASEL_LIBRIME_REVISION = revision}})
  end
  local function configure_and_build(arch, target)
    print("Configuring Weasel for " .. arch)
    xmake({"f", "-p", "windows", "-a", arch, "-m", "release", "--toolchain=msvc", "--tests=n", "-y"})
    print("Building Weasel for " .. arch)
    xmake(target and {"build", target} or {"build"})
  end

  -- 32-bit applications also need their matching TSF DLL.
  configure_and_build("x86", "WeaselTSF")
  configure_and_build("x64")
end

function copy(source, dest, relative)
  local src, dst = path.join(source, relative), path.join(dest, relative)
  assert(os.isfile(src), "missing distribution input: " .. src)
  os.mkdir(path.directory(dst))
  os.cp(src, dst)
end

function stage(root, dest)
  import("install_data", {rootdir = path.join(root, "xmake", "install")})
  import("plum_release", {rootdir = path.join(root, "xmake", "packages")})
  local output = path.join(root, "output")
  for _, file in ipairs({"COPYING-WinSparkle.txt", "COPYING-WinSparkle-expat.txt",
    "COPYING-WIL.txt", "data/weasel.yaml", "data/rabbit.yaml", "weasel.dll", "weaselx64.dll",
    "WeaselServer.exe", "weasel-config.exe", "weasel-config-ui.exe",
    "rime.dll", "WinSparkle.dll"}) do
    copy(output, dest, file)
  end
  os.cp(path.join(output, "data", "opencc"), path.join(dest, "data"))
  assert(os.isfile(path.join(dest, "data", "opencc", "s2t.json")), "missing OpenCC data")
  print("Staging bundled input schemes")
  install_data.stage(path.join(root, "build", "installer-sources"), dest)
  print("Staging plum-rs")
  plum_release.stage_one(path.join(root, "build", "installer-sources"), dest, "x64")
  os.cp(path.join(root, "LICENSE.txt"), dest)
  os.cp(path.join(root, "README.md"), path.join(dest, "README.txt"))
end
