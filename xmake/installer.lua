task("installer")
  set_category("plugin")
  on_run(function()
    import("core.base.option")
    import("lib.detect.find_tool")
    local root = os.projectdir()
    import("version", {rootdir = path.join(root, "xmake")})
    import("install_data", {rootdir = path.join(root, "xmake")})
    import("plum_release", {rootdir = path.join(root, "xmake")})

    local nsis = option.get("makensis")
    if nsis then
      nsis = path.absolute(nsis)
    else
      local tool = find_tool("makensis")
      nsis = tool and tool.program
      if not nsis then
        for _, key in ipairs({"ProgramFiles(x86)", "ProgramFiles"}) do
          for _, name in ipairs({"NSIS/makensis.exe", "NSIS/Bin/makensis.exe"}) do
            local base = os.getenv(key)
            local exe = base and path.join(base, name)
            if exe and os.isfile(exe) then nsis = exe; break end
          end
          if nsis then break end
        end
      end
    end
    assert(nsis, "NSIS not found: put makensis on PATH or pass --makensis=PATH")

    -- 7-Zip is now a build tool only; never bundle the old runtime copy.
    local sevenzip = option.get("sevenzip")
    if sevenzip then
      sevenzip = path.absolute(sevenzip)
    else
      local tool = find_tool("7z")
      sevenzip = tool and tool.program
      if not sevenzip then
        for _, key in ipairs({"ProgramFiles", "ProgramFiles(x86)"}) do
          local base = os.getenv(key)
          local exe = base and path.join(base, "7-Zip", "7z.exe")
          if exe and os.isfile(exe) then sevenzip = exe; break end
        end
      end
    end
    assert(sevenzip, "7-Zip not found: put 7z on PATH or pass --sevenzip=PATH")

    local function xmake(args)
      -- An explicit BOOST_ROOT is valid for a single architecture only.
      os.vrunv(os.programfile(), args, {curdir = root, envs = {BOOST_ROOT = ""}})
    end
    local function build(arch, target)
      print("Building Weasel for " .. arch)
      xmake({"f", "-p", "windows", "-a", arch, "-m", "release", "--toolchain=msvc", "-y"})
      xmake(target and {"build", target} or {"build"})
    end

    local arm64 = option.get("arm64")
    local arm32 = option.get("arm32")
    assert(not arm32 or arm64, "--arm32 requires --arm64")
    if arm32 then build("arm", "WeaselTSF") end
    if arm64 then
      build("arm64", "WeaselARM64X")
    end
    build("x86")
    build("x64")
    xmake({"build", "weasel-config-ui"})

    local vars = {}
    for _, define in ipairs(version.defines(root)) do
      local key, value = define:match("^(.-)=(.+)$")
      vars[key] = value
    end
    local output = path.join(root, "output")
    local archives = path.join(output, "archives")
    local staging = os.tmpfile()
    local dest = path.join(staging, "payload")
    os.mkdir(dest)
    os.mkdir(archives)
    local stem = "weasel-" .. vars.PRODUCT_VERSION
    local installer = stem .. "-installer.exe"
    local symbols = stem .. "-symbols.7z"

    -- Stage explicit inputs instead of packaging old contents of output/data.
    try {
      function()
        local function copy(relative)
          local src, dst = path.join(output, relative), path.join(dest, relative)
          assert(os.isfile(src), "missing installer input: " .. src)
          os.mkdir(path.directory(dst))
          os.cp(src, dst)
        end
        for _, file in ipairs({"install.nsi",
          "start_service.bat", "stop_service.bat", "COPYING-WinSparkle.txt",
          "COPYING-WinSparkle-expat.txt", "data/weasel.yaml", "WeaselSetup.exe", "WeaselLanguageProfile.ps1",
          "weasel.dll", "weaselx64.dll", "weasel-config-ui.exe"}) do
          copy(file)
        end
        for _, prefix in ipairs({"", "Win32/"}) do
          for _, file in ipairs({"WeaselDeployer.exe", "WeaselServer.exe", "weasel-config.exe", "rime.dll", "WinSparkle.dll"}) do
            copy(prefix .. file)
          end
        end
        if arm64 then
          copy("weaselARM64.dll")
          copy("weaselARM64X.dll")
        end
        if arm32 then copy("weaselARM.dll") end
        os.cp(path.join(output, "data", "opencc"), path.join(dest, "data"))
        assert(os.isfile(path.join(dest, "data", "opencc", "s2t.json")), "missing OpenCC data")
        install_data.stage(path.join(root, "build", "installer-sources"), dest)
        plum_release.stage_all(path.join(root, "build", "installer-sources"), dest)
        os.cp(path.join(root, "LICENSE.txt"), dest)
        os.cp(path.join(root, "README.md"), path.join(dest, "README.txt"))
        os.mkdir(path.join(staging, "resource"))
        os.cp(path.join(root, "resource", "weasel.ico"), path.join(staging, "resource"))
        os.mkdir(path.join(dest, "archives"))

        local args = {"/V2", "/DWEASEL_VERSION=" .. version.base(root),
          "/DWEASEL_BUILD=" .. vars.VERSION_BUILD, "/DPRODUCT_VERSION=" .. vars.PRODUCT_VERSION}
        if arm64 then table.insert(args, "/DWEASEL_ARM64") end
        if arm32 then table.insert(args, "/DWEASEL_ARM32") end
        table.insert(args, path.join(dest, "install.nsi"))
        os.vrunv(nsis, args)

        local pdbs = {"weasel.pdb", "weaselx64.pdb", "WeaselSetup.pdb",
          "WeaselDeployer.pdb", "WeaselServer.pdb", "weasel-config-ui.pdb", "weasel-config.pdb",
          "Win32/WeaselDeployer.pdb", "Win32/WeaselServer.pdb", "Win32/weasel-config.pdb"}
        if arm64 then table.insert(pdbs, "weaselARM64.pdb") end
        if arm32 then table.insert(pdbs, "weaselARM.pdb") end
        for _, file in ipairs(pdbs) do copy(file) end
        os.vrunv(sevenzip, table.join({"a", "-t7z", path.join(staging, symbols)}, pdbs),
          {curdir = dest})
        os.vrunv(sevenzip, {"t", path.join(dest, "archives", installer)})
        os.cp(path.join(dest, "archives", installer), path.join(archives, installer))
        os.cp(path.join(staging, symbols), path.join(archives, symbols))
        print("Installer: " .. path.join(archives, installer))
      end,
      catch {function(errors) raise(errors) end},
      finally {function() os.tryrm(staging) end}
    }
  end)
  set_menu {
    usage = "xmake installer [options]",
    description = "Build and package Weasel without touching the installed input method.",
    options = {
      {nil, "makensis", "kv", nil, "Path to makensis.exe."},
      {nil, "sevenzip", "kv", nil, "Path to the build-time 7z.exe."},
      {nil, "arm64", "k", nil, "Include ARM64 and ARM64X TSF DLLs."},
      {nil, "arm32", "k", nil, "Also include the legacy ARM TSF DLL (requires --arm64)."}
    }
  }
task_end()