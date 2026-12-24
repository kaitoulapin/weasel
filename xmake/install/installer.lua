task("installer")
  set_category("plugin")
  on_run(function()
    import("core.base.option")
    local root = os.projectdir()
    import("version", {rootdir = path.join(root, "xmake", "version")})

    import("tools", {rootdir = path.join(root, "xmake", "install")})
    local iscc = tools.iscc(option.get("iscc"))
    -- 7-Zip is a build tool only, never a bundled runtime dependency.
    local sevenzip = tools.sevenzip(option.get("sevenzip"))

    import("payload", {rootdir = path.join(root, "xmake", "install")})
    payload.build(root)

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
        print("Staging installer files")
        local function copy(relative)
          payload.copy(output, dest, relative)
        end
        payload.stage(root, dest, sevenzip)
        local installer_source = path.join(root, "installer")
        payload.copy(installer_source, dest, "install.iss")
        payload.copy(installer_source, dest, "install-path.iss")
        os.mkdir(path.join(staging, "resource"))
        os.cp(path.join(root, "resource", "weasel.ico"), path.join(staging, "resource"))
        -- Use pre-rendered shortcut icons, without adding an image tool dependency.
        local icon_src = path.join(root, "resource", "shortcut-icons")
        local icon_dst = path.join(staging, "resource", "shortcut-icons")
        os.mkdir(path.join(icon_dst, "fluent"))
        for _, name in ipairs({"update", "uninstall", "manual", "settings"}) do
          os.cp(path.join(icon_src, name .. ".ico"), icon_dst)
        end
        os.cp(path.join(icon_src, "fluent", "LICENSE"), path.join(icon_dst, "fluent"))
        os.mkdir(path.join(dest, "archives"))

        local args = {"/Qp", "/O" .. path.join(dest, "archives"), "/F" .. stem .. "-installer", "/DWEASEL_VERSION=" .. version.base(root),
          "/DWEASEL_BUILD=" .. vars.VERSION_BUILD, "/DWEASEL_PRODUCT_VERSION=" .. vars.PRODUCT_VERSION}
        table.insert(args, path.join(dest, "install.iss"))
        print("Compiling installer with Inno Setup")
        os.execv(iscc, args, {curdir = dest})

        local pdbs = {"weasel.pdb", "weaselx64.pdb",
          "WeaselServer.pdb", "weasel-config-ui.pdb", "weasel-config.pdb"}
        for _, file in ipairs(pdbs) do copy(file) end
        print("Compressing debug symbols")
        os.execv(sevenzip, table.join({"a", "-t7z", path.join(staging, symbols)}, pdbs),
          {curdir = dest})
        assert(os.isfile(path.join(dest, "archives", installer)), "Inno Setup did not produce the installer")
        print("Verifying debug symbol archive")
        os.execv(sevenzip, {"t", path.join(staging, symbols)})
        os.cp(path.join(dest, "archives", installer), path.join(archives, installer))
        os.cp(path.join(staging, symbols), path.join(archives, symbols))
        print("Installer: " .. path.join(archives, installer))
        print("Symbols: " .. path.join(archives, symbols))
      end,
      catch {function(errors) raise(errors) end},
      finally {function() os.tryrm(staging) end}
    }
  end)
  set_menu {
    usage = "xmake installer [options]",
    description = "Build and package Weasel without touching the installed input method.",
    options = {
      {nil, "iscc", "kv", nil, "Path to ISCC.exe or the Inno Setup 7 directory."},
      {nil, "sevenzip", "kv", nil, "Path to 7z.exe or the 7-Zip installation directory."},
    }
  }
task_end()
