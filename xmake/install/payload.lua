-- Build the native runtime and every TSF view required by the target OS.
function tsf_files(arch)
  if arch == "x64" then return {"weasel.dll", "weaselx64.dll"} end
  assert(arch == "arm64", "unsupported package architecture: " .. tostring(arch))
  return {"weasel.dll", "weaselx64.dll", "weaselARM64.dll", "weaselARM64X.dll"}
end

-- Distinguish opt-in renderer artifacts from Classic builds of the same commit.
function variant_suffix(independent, sparse, diagnostics)
  local renderer = (sparse == "y" or sparse == true) and "-independent-vello-gpu" or
    ((independent == "y" or independent == true) and "-independent" or "")
  return renderer .. ((diagnostics == "y" or diagnostics == true) and "-tsf-diagnostics" or "")
end

-- This metadata is deliberately separate from the common signed runtime:
-- it identifies the actual bundle even after users change input schemas.
function write_update_identity(dest, arch, flavor, variant, kind, vello)
  local name = variant == "" and "classic" or variant:sub(2)
  if name == "classic" and (vello == "y" or vello == true) then name = "vello" end
  os.mkdir(path.join(dest, "metadata"))
  io.writefile(path.join(dest, "metadata", "rabbit-update.txt"),
    table.concat({"rabbit-update-v1", arch, flavor, name, kind}, "\n") .. "\n")
end

function build(root, arch, vello, independent, sparse, diagnostics)
  tsf_files(arch)
  -- Xmake normalizes y/n task option values to booleans.
  if type(vello) == "boolean" then vello = vello and "y" or "n" end
  assert(vello == "y" or vello == "n", "--vello must be y or n")
  if type(independent) == "boolean" then independent = independent and "y" or "n" end
  assert(independent == "y" or independent == "n", "--independent-rendering must be y or n")
  if type(sparse) == "boolean" then sparse = sparse and "y" or "n" end
  sparse = sparse or "n"
  assert(sparse == "y" or sparse == "n", "--vello-gpu must be y or n")
  if type(diagnostics) == "boolean" then diagnostics = diagnostics and "y" or "n" end
  diagnostics = diagnostics or "n"
  assert(diagnostics == "y" or diagnostics == "n", "--tsf-diagnostics must be y or n")
  assert(sparse ~= "y" or independent == "y", "--vello-gpu=y requires --independent-rendering=y")
  assert(independent ~= "y" or vello == "y", "independent rendering currently requires --vello=y")
  import("librime_revision", {rootdir = path.join(root, "xmake", "packages")})
  local revision = librime_revision.resolve()
  print("Building with Rabbit librime " .. revision)
  local function xmake(args)
    os.execv(os.programfile(), args, {curdir = root, envs = {WEASEL_LIBRIME_REVISION = revision, WEASEL_LIBRIME_DELIVERY = librime_revision.delivery()}})
  end
  local function configure_and_build(target_arch, target)
    local renderer = target and "n" or vello
    print("Configuring Weasel for " .. target_arch .. " (Vello: " .. renderer .. ")")
    xmake({"f", "-p", "windows", "-a", target_arch, "-m", "release", "--toolchain=msvc", "--tests=n", "--vello=" .. renderer, "--independent-rendering=" .. independent, "--vello-gpu=" .. (target and "n" or sparse), "--tsf-diagnostics=" .. diagnostics, "-y"})
    print("Building Weasel for " .. target_arch)
    xmake(target and {"build", target} or {"build"})
  end
  configure_and_build("x86", "weasel-tsf")
  if arch == "arm64" then configure_and_build("x64", "weasel-tsf") end
  configure_and_build(arch)
  if independent == "y" then xmake({"build", "weasel-renderer"}) end
  if arch == "arm64" then xmake({"build", "weasel-tsf-arm64x"}) end
end

function copy(source, dest, relative)
  local src, dst = path.join(source, relative), path.join(dest, relative)
  assert(os.isfile(src), "missing distribution input: " .. src)
  os.mkdir(path.directory(dst))
  os.cp(src, dst)
end

function symbols(root, dest, arch, independent)
  import("windows_arch", {rootdir = path.join(root, "xmake", "windows")})
  local files = {"WeaselServer.pdb", "weasel-config.pdb", "weasel-config-ui.pdb"}
  for _, name in ipairs(files) do copy(windows_arch.output_dir(root, arch), dest, name) end
  if independent == "y" or independent == true then
    copy(path.join(root, "build", "renderer-stage", arch), dest, "weasel_renderer.pdb")
    table.insert(files, "weasel_renderer.pdb")
  end
  for _, name in ipairs(tsf_files(arch)) do
    if name ~= "weaselARM64X.dll" then
      local pdb = name:gsub("%.dll$", ".pdb")
      copy(path.join(root, "output"), dest, pdb)
      table.insert(files, pdb)
    end
  end
  return files
end

function stage(root, dest, sevenzip, arch, flavor, independent, signer, signed_cache)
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
  if independent == "y" or independent == true then
    copy(path.join(root, "build", "renderer-stage", arch), dest, "weasel-renderer.exe")
  end
  for _, file in ipairs(tsf_files(arch)) do copy(output, dest, file) end
  os.mkdir(path.join(dest, "data"))
  os.cp(path.join(runtime, "data", "opencc"), path.join(dest, "data"))
  assert(os.isfile(path.join(dest, "data", "opencc", "s2t.json")), "missing OpenCC data")
  print("Staging bundled input schemes: " .. flavor)
  if flavor == "origin" then copy(output, dest, "data/weasel.yaml") end
  install_data.stage(path.join(root, "build", "installer-sources"), dest, sevenzip, flavor)
  copy(output, dest, "data/rabbit.yaml")
  import("signing", {rootdir = path.join(root, "xmake", "install")})
  signing.stage(signer, dest, arch, independent, signed_cache)
  print("Staging plum-rs")
  plum_release.stage_one(path.join(root, "build", "installer-sources"), dest, arch)
  local docs = path.join(dest, "docs")
  os.mkdir(docs)
  for _, name in ipairs({"COPYING-plum-rs.txt", "COPYING-WinSparkle.txt",
    "COPYING-WinSparkle-expat.txt", "COPYING-WIL.txt"}) do
    os.mv(path.join(dest, name), docs)
  end
  if flavor == "ice" then os.mv(path.join(dest, "COPYING-rime-ice.txt"), docs) end
  copy(root, docs, "LICENSE.txt")
  os.cp(path.join(root, "README.md"), path.join(docs, "README.txt"))
  os.cp(path.join(root, "docs", "README-UPSTREAM.md"), path.join(docs, "README-UPSTREAM.txt"))
  os.cp(path.join(root, "resource", "shortcut-icons", "fluent", "LICENSE"),
    path.join(docs, "COPYING-FluentSystemIcons.txt"))
  bundle_manifest.write(dest)
end
