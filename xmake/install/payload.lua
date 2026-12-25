-- Build the native runtime and every TSF view required by the target OS.
function tsf_files(arch)
  if arch == "x64" then return {"weasel.dll", "weaselx64.dll"} end
  assert(arch == "arm64", "unsupported package architecture: " .. tostring(arch))
  return {"weasel.dll", "weaselx64.dll", "weaselARM64.dll", "weaselARM64X.dll"}
end

function build(root, arch, vello)
  tsf_files(arch)
  -- Xmake normalizes y/n task option values to booleans.
  if type(vello) == "boolean" then vello = vello and "y" or "n" end
  assert(vello == "y" or vello == "n", "--vello must be y or n")
  import("librime_head", {rootdir = path.join(root, "xmake", "packages")})
  local revision = librime_head.resolve()
  print("Building with Rabbit librime " .. revision)
  local function xmake(args)
    os.execv(os.programfile(), args, {curdir = root, envs = {WEASEL_LIBRIME_REVISION = revision}})
  end
  local function configure_and_build(target_arch, target)
    local renderer = target and "n" or vello
    print("Configuring Weasel for " .. target_arch .. " (Vello: " .. renderer .. ")")
    xmake({"f", "-p", "windows", "-a", target_arch, "-m", "release", "--toolchain=msvc", "--tests=n", "--vello=" .. renderer, "-y"})
    print("Building Weasel for " .. target_arch)
    xmake(target and {"build", target} or {"build"})
  end
  configure_and_build("x86", "WeaselTSF")
  if arch == "arm64" then configure_and_build("x64", "WeaselTSF") end
  configure_and_build(arch)
  if arch == "arm64" then xmake({"build", "WeaselARM64X"}) end
end

function copy(source, dest, relative)
  local src, dst = path.join(source, relative), path.join(dest, relative)
  assert(os.isfile(src), "missing distribution input: " .. src)
  os.mkdir(path.directory(dst))
  os.cp(src, dst)
end

function symbols(root, dest, arch)
  import("windows_arch", {rootdir = path.join(root, "xmake", "windows")})
  local files = {"WeaselServer.pdb", "weasel-config.pdb", "weasel-config-ui.pdb"}
  for _, name in ipairs(files) do copy(windows_arch.output_dir(root, arch), dest, name) end
  for _, name in ipairs(tsf_files(arch)) do
    if name ~= "weaselARM64X.dll" then
      local pdb = name:gsub("%.dll$", ".pdb")
      copy(path.join(root, "output"), dest, pdb)
      table.insert(files, pdb)
    end
  end
  return files
end

function stage(root, dest, sevenzip, arch, flavor)
  import("bundle_manifest", {rootdir = path.join(root, "xmake", "install")})
  import("install_data", {rootdir = path.join(root, "xmake", "install")})
  import("plum_release", {rootdir = path.join(root, "xmake", "packages")})
  import("windows_arch", {rootdir = path.join(root, "xmake", "windows")})
  local output = path.join(root, "output")
  local runtime = windows_arch.output_dir(root, arch)
  for _, file in ipairs({"COPYING-WinSparkle.txt", "COPYING-WinSparkle-expat.txt",
    "COPYING-WIL.txt", "WeaselServer.exe", "weasel-config.exe",
    "rime.dll", "WinSparkle.dll"}) do
    copy(runtime, dest, file)
  end
  copy(runtime, dest, "weasel-config-ui.exe")
  for _, file in ipairs(tsf_files(arch)) do copy(output, dest, file) end
  os.mkdir(path.join(dest, "data"))
  os.cp(path.join(runtime, "data", "opencc"), path.join(dest, "data"))
  assert(os.isfile(path.join(dest, "data", "opencc", "s2t.json")), "missing OpenCC data")
  print("Staging bundled input schemes: " .. flavor)
  if flavor == "origin" then copy(output, dest, "data/weasel.yaml") end
  install_data.stage(path.join(root, "build", "installer-sources"), dest, sevenzip, flavor)
  copy(output, dest, "data/rabbit.yaml")
  bundle_manifest.write(dest)
  print("Staging plum-rs")
  plum_release.stage_one(path.join(root, "build", "installer-sources"), dest, arch)
  os.cp(path.join(root, "LICENSE.txt"), dest)
  os.cp(path.join(root, "README.md"), path.join(dest, "README.txt"))
end
