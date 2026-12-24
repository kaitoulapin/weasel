task("portable")
  set_category("plugin")
  on_run(function()
    import("core.base.option")
    local root = os.projectdir()
    import("version", {rootdir = path.join(root, "xmake", "version")})
    import("tools", {rootdir = path.join(root, "xmake", "install")})
    import("payload", {rootdir = path.join(root, "xmake", "install")})
    local sevenzip = tools.sevenzip(option.get("sevenzip"))
    payload.build(root)
    local product
    for _, define in ipairs(version.defines(root)) do
      product = product or define:match("^PRODUCT_VERSION=(.+)$")
    end
    local stem = "weasel-" .. assert(product) .. "-portable-x64"
    local archives = path.join(root, "output", "archives")
    local staging = os.tmpfile()
    local dest = path.join(staging, stem)
    local archive = path.join(staging, stem .. ".7z")
    os.mkdir(dest)
    os.mkdir(archives)
    try {
      function()
        print("Staging portable files")
        payload.stage(root, dest, sevenzip)
        local docs = path.join(dest, "docs")
        os.mkdir(docs)
        for _, name in ipairs({"LICENSE.txt", "README.txt", "COPYING-plum-rs.txt", "COPYING-rime-ice.txt",
          "COPYING-WinSparkle.txt", "COPYING-WinSparkle-expat.txt", "COPYING-WIL.txt"}) do
          os.mv(path.join(dest, name), docs)
        end
        os.cp(path.join(root, "docs", "README-PORTABLE.md"), docs)
        for _, name in ipairs({"install.bat", "uninstall.bat"}) do
          payload.copy(path.join(root, "xmake", "install", "portable"), dest, name)
        end
        print("Compressing portable distribution")
        os.execv(sevenzip, {"a", "-t7z", "-mx=9", archive, stem}, {curdir = staging})
        print("Verifying portable archive")
        os.execv(sevenzip, {"t", archive})
        os.cp(archive, path.join(archives, stem .. ".7z"))
        print("Portable: " .. path.join(archives, stem .. ".7z"))
      end,
      catch {function(errors) raise(errors) end},
      finally {function() os.tryrm(staging) end}
    }
  end)
  set_menu {
    usage = "xmake portable [options]",
    description = "Build a portable x64 7-Zip package without installing Weasel.",
    options = {
      {nil, "sevenzip", "kv", nil, "Path to 7z.exe or the 7-Zip installation directory."},
    }
  }
task_end()
