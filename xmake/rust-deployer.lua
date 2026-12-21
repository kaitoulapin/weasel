-- Native regression tests link the Deployer C ABI without building an EXE.
target("weasel_deployer_ffi")
  set_kind("static")
  set_default(false)
  add_packages("weasel-librime-sdk")
  on_build(function(target)
    import("rust-native", {alias = "rust_native", rootdir = path.join(os.projectdir(), "xmake")})
    rust_native.build(target, "weasel-deployer")
  end)
target_end()

rule("weasel.link-rust-deployer")
  after_load(function(target)
    import("rust-native", {alias = "rust_native", rootdir = path.join(os.projectdir(), "xmake")})
    rust_native.link(target, "weasel_deployer_ffi")
  end)
rule_end()

-- Xmake still owns C++, the SDK, .rc compilation and the manifest. Cargo
-- owns the Rust entry point and final link, not a second native build.
rule("weasel.rust-deployer-exe")
  on_link(function(target)
    import("core.project.depend")
    import("core.base.option")
    import("lib.detect.find_tool")

    local cargo = assert(find_tool("cargo"), "install Rust with rustup (Cargo is required)")
    local project = os.projectdir()
    local workspace = path.join(project, "rust")
    local crate = path.join(workspace, "weasel-deployer")
    local manifest = path.join(crate, "Cargo.toml")
    local triple = is_arch("x86") and "i686-pc-windows-msvc" or "x86_64-pc-windows-msvc"
    local profile = is_mode("debug") and "dev" or "release"
    local cargo_dir = path.absolute(path.join(target:objectdir(), "deployer-cargo"))
    local targetfile = path.absolute(target:targetfile())
    local objects = {}
    for _, object in ipairs(target:objectfiles()) do
      table.insert(objects, path.absolute(object))
    end
    local linker, native = target:linker():linkargv(objects, targetfile, {
      target = target, rawargs = true
    })
    local features = target:name() == "TestDeployerAtl" and
                     "deployer-atl-probe" or "deployer-exe"
    local args = {
      "rustc", "--locked", "--manifest-path", manifest, "--target", triple,
      "--target-dir", cargo_dir, "--profile", profile, "--features", features,
      "--bin", "WeaselDeployer", "--", "-Clinker=" .. linker
    }
    for _, flag in ipairs(native) do
      local option, value = flag:match("^[-/]([%w_]+):(.+)$")
      option = option and option:lower()
      -- Cargo owns the EXE/PDB paths. The other flags include the existing
      -- native libraries, resource object and DPI manifest.
      if option ~= "out" and option ~= "pdb" and option ~= "implib" then
        if option == "libpath" or option == "manifestinput" then
          flag = "/" .. option .. ":" .. path.absolute(value)
        end
        table.insert(args, "-Clink-arg=" .. flag)
      end
    end

    -- rustc enables /OPT:REF, under which MSVC LTCG drops the selectany ATL
    -- window module initializer. Preserve the native startup objects: an
    -- uninitialized ATL critical section crashes the first WTL dialog.
    table.insert(args, "-Clink-arg=/OPT:NOREF")
    local inputs = table.join(objects, {
      path.join(project, "xmake", "PerMonitorHighDPIAware.manifest")
    })
    for _, dep in ipairs(target:orderdeps()) do
      if dep:kind() == "static" then
        table.insert(inputs, path.absolute(dep:targetfile()))
      end
    end
    local files = table.join(inputs, os.files(path.join(crate, "src", "**.rs")), {
      manifest, path.join(crate, "build.rs"),
      path.join(workspace, "Cargo.toml"), path.join(workspace, "Cargo.lock"),
      path.join(workspace, "version.rs"), path.join(project, "VERSION")
    })
    depend.on_changed(function()
      os.mkdir(cargo_dir)
      local input_manifest = path.join(cargo_dir, "native-link-inputs.txt")
      local input_list = table.concat(inputs, "\n") .. "\n"
      if not os.isfile(input_manifest) or io.readfile(input_manifest) ~= input_list then
        io.writefile(input_manifest, input_list)
      end
      local sdk = target:pkg("weasel-librime-sdk")
      local envs = table.join(target:toolchain("msvc"):runenvs(), {
        CARGO_ENCODED_RUSTFLAGS = "-Ctarget-feature=+crt-static",
        LIBRIME_SYS_SDK_DIR = sdk:installdir(),
        WEASEL_DEPLOYER_LINK_INPUTS = input_manifest
      })
      os.vrunv(cargo.program, args, {envs = envs})
      local built = path.join(cargo_dir, triple, profile == "dev" and "debug" or profile)
      os.mkdir(path.directory(targetfile))
      os.cp(path.join(built, "WeaselDeployer.exe"), targetfile)
      os.cp(path.join(built, "WeaselDeployer.pdb"),
            path.join(path.directory(targetfile), path.basename(targetfile) .. ".pdb"))
    end, {dependfile = target:dependfile(), lastmtime = os.mtime(targetfile),
          changed = target:is_rebuilt(), files = files, values = args,
          dryrun = option.get("dry-run")})
  end)
rule_end()
