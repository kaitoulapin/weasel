task("portable")
  set_category("plugin")
  on_run(function()
    import("core.base.option")
    local root = os.projectdir()
    import("version", {rootdir = path.join(root, "xmake", "version")})
    import("tools", {rootdir = path.join(root, "xmake", "install")})
    import("payload", {rootdir = path.join(root, "xmake", "install")})
    local sevenzip = tools.sevenzip(option.get("sevenzip"))
    import("install_data", {rootdir = path.join(root, "xmake", "install")})
    import("signing", {rootdir = path.join(root, "xmake", "install")})
    local signer = signing.settings()
    local arch = option.get("arch")
    local flavors = install_data.flavors(option.get("flavor"))
    payload.build(root, arch, option.get("vello"), option.get("independent-rendering"), option.get("vello-gpu"), option.get("tsf-diagnostics"))
    local archives = path.join(root, "output", "archives")
    local staging = os.tmpfile()
    os.mkdir(archives)
    try {
      function()
        for _, flavor in ipairs(flavors) do
          local independent = option.get("independent-rendering")
          local variant = payload.variant_suffix(independent, option.get("vello-gpu"), option.get("tsf-diagnostics"))
          local stem = "weasel-" .. arch .. "-" .. version.artifact_version(root) .. variant .. "-" .. flavor .. "-portable"
          local dest = path.join(staging, stem)
          local archive = path.join(staging, stem .. ".7z")
          os.mkdir(dest)
          print("Staging portable files: " .. flavor)
          payload.stage(root, dest, sevenzip, arch, flavor, option.get("independent-rendering"),
            signer, path.join(staging, "signed-runtime"))
          payload.write_update_identity(dest, arch, flavor, variant, "portable", option.get("vello"))
          local docs = path.join(dest, "docs")
          os.mkdir(docs)
          for _, name in ipairs({"LICENSE.txt", "README.txt", "COPYING-plum-rs.txt",
            "COPYING-WinSparkle.txt", "COPYING-WinSparkle-expat.txt", "COPYING-WIL.txt"}) do
            os.mv(path.join(dest, name), docs)
          end
          if flavor == "ice" then os.mv(path.join(dest, "COPYING-rime-ice.txt"), docs) end
          os.cp(path.join(root, "docs", "user", "README-PORTABLE.md"), docs)
          for _, name in ipairs({"install.bat", "uninstall.bat"}) do
            payload.copy(path.join(root, "xmake", "install", "portable"), dest, name)
          end
          print("Compressing portable distribution")
          os.execv(sevenzip, {"a", "-t7z", "-mx=9", archive, stem}, {curdir = staging})
          print("Verifying portable archive")
          os.execv(sevenzip, {"t", archive})
          os.cp(archive, path.join(archives, stem .. ".7z"))
          print("Portable: " .. path.join(archives, stem .. ".7z"))
        end
      end,
      catch {function(errors) raise(errors) end},
      finally {function() os.tryrm(staging) end}
    }
  end)
  set_menu {
    usage = "xmake portable [options]",
    description = "Build a portable 7-Zip package without installing Weasel.",
    options = {
      {nil, "arch", "kv", "x64", "Target architecture: x64, arm64."},
      {nil, "flavor", "kv", "ice", "Input scheme bundle: origin, ice, all."},
      {nil, "vello", "kv", "n", "Include the experimental Vello renderer: y, n."},
      {nil, "vello-gpu", "kv", "n", "Use the sparse strips Vello GPU renderer: y, n."},
      {nil, "independent-rendering", "kv", "n", "Include the independent candidate renderer: y, n."},
      {nil, "tsf-diagnostics", "kv", "n", "Include TSF ETW and candidate-coordinate diagnostics: y, n."},
      {nil, "sevenzip", "kv", nil, "Path to 7z.exe or the 7-Zip installation directory."},
    }
  }
task_end()
