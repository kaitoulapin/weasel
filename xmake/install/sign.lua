task("sign")
  set_category("plugin")
  on_run(function()
    import("core.base.option")
    local root = os.projectdir()
    import("signing", {rootdir = path.join(root, "xmake", "install")})
    import("windows_arch", {rootdir = path.join(root, "xmake", "windows")})
    local config = assert(signing.settings(), "set WEASEL_SIGNING_CERT_THUMBPRINT before signing")
    local arch = option.get("arch")
    local runtime = windows_arch.output_dir(root, arch)
    for _, name in ipairs(signing.names(arch, false)) do
      signing.sign(config, path.join(runtime, name))
    end
    local tsf = ({x86 = "weasel.dll", x64 = "weaselx64.dll", arm64 = "weaselARM64.dll"})[arch]
    signing.sign(config, path.join(root, "output", tsf))
    if arch == "arm64" and os.isfile(path.join(root, "output", "weaselARM64X.dll")) then
      signing.sign(config, path.join(root, "output", "weaselARM64X.dll"))
    end
    if option.get("independent-rendering") then
      signing.sign(config, path.join(root, "build", "renderer-stage", arch, "weasel-renderer.exe"))
    end
  end)
  set_menu {
    usage = "xmake sign [options]",
    description = "Sign existing build outputs with a certificate in CurrentUser\\My.",
    options = {
      {nil, "arch", "kv", "x64", "Target architecture: x86, x64, arm64."},
      {nil, "independent-rendering", "k", nil, "Also sign the independent renderer."},
    }
  }
task_end()
