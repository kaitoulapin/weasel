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
    import("install_data", {rootdir = path.join(root, "xmake", "install")})
    import("signing", {rootdir = path.join(root, "xmake", "install")})
    local signer = signing.settings()
    local arch = option.get("arch")
    local flavors = install_data.flavors(option.get("flavor"))
    payload.build(root, arch, option.get("vello"), option.get("independent-rendering"), option.get("vello-gpu"), option.get("tsf-diagnostics"))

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
    local independent = option.get("independent-rendering")
    local variant = payload.variant_suffix(independent, option.get("vello-gpu"), option.get("tsf-diagnostics"))
    local stem = "weasel-" .. arch .. "-" .. version.artifact_version(root) .. variant
    local symbols = stem .. "-symbols.7z"

    -- Stage explicit inputs instead of packaging old contents of output/data.
    try {
      function()
        for _, flavor in ipairs(flavors) do
          local dest = path.join(staging, flavor)
          os.mkdir(dest)
          local name = stem .. "-" .. flavor .. "-installer"
          local installer = name .. ".exe"
          print("Staging installer files: " .. flavor)
          payload.stage(root, dest, sevenzip, arch, flavor, option.get("independent-rendering"),
            signer, path.join(staging, "signed-runtime"))
          payload.write_update_identity(dest, arch, flavor, variant, "installer", option.get("vello"))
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

          local args = {"/Qp", "/O" .. path.join(dest, "archives"), "/F" .. name, "/DWEASEL_ARCH=" .. arch, "/DWEASEL_FLAVOR=" .. flavor, "/DWEASEL_VERSION=" .. version.base(root),
            "/DWEASEL_BUILD=" .. vars.VERSION_BUILD, "/DWEASEL_PRODUCT_VERSION=" .. vars.PRODUCT_VERSION}
          args = table.join(args, signing.installer_args(signer))
          table.insert(args, path.join(dest, "install.iss"))
          print("Compiling installer with Inno Setup")
          os.execv(iscc, args, {curdir = dest})

          assert(os.isfile(path.join(dest, "archives", installer)), "Inno Setup did not produce the installer")
          signing.verify(signer, path.join(dest, "archives", installer))
          os.cp(path.join(dest, "archives", installer), path.join(archives, installer))
          print("Installer: " .. path.join(archives, installer))
        end

        local pdbs = payload.symbols(root, dest, arch, option.get("independent-rendering"))
        print("Compressing debug symbols")
        os.execv(sevenzip, table.join({"a", "-t7z", path.join(staging, symbols)}, pdbs),
          {curdir = dest})
        print("Verifying debug symbol archive")
        os.execv(sevenzip, {"t", path.join(staging, symbols)})
        os.cp(path.join(staging, symbols), path.join(archives, symbols))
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
      {nil, "arch", "kv", "x64", "Target architecture: x64, arm64."},
      {nil, "flavor", "kv", "ice", "Input scheme bundle: origin, ice, all."},
      {nil, "vello", "kv", "n", "Include the experimental Vello renderer: y, n."},
      {nil, "vello-gpu", "kv", "n", "Use the sparse strips Vello GPU renderer: y, n."},
      {nil, "independent-rendering", "kv", "n", "Include the independent candidate renderer: y, n."},
      {nil, "tsf-diagnostics", "kv", "n", "Include TSF ETW and candidate-coordinate diagnostics: y, n."},
      {nil, "iscc", "kv", nil, "Path to ISCC.exe or the Inno Setup 7 directory."},
      {nil, "sevenzip", "kv", nil, "Path to 7z.exe or the 7-Zip installation directory."},
    }
  }
task_end()
