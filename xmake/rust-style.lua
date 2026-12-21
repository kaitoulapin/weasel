target("weasel_core")
  set_kind("static")
  add_packages("weasel-librime-sdk")
  on_build(function (target)
    import("lib.detect.find_tool")
    local cargo = assert(find_tool("cargo"), "install Rust with rustup (Cargo is required)")
    local triple = is_arch("x86") and "i686-pc-windows-msvc" or "x86_64-pc-windows-msvc"
    local crate_dir = path.join(os.projectdir(), "rust", "weasel-core")
    local profile = is_mode("debug") and "dev" or "release"
    local profile_dir = profile == "dev" and "debug" or profile
    local cargo_dir = path.join(target:objectdir(), "cargo")
    -- Match the /MT runtime of the native targets, including dependencies.
    os.vrunv(cargo.program, {
      "build", "--locked", "--manifest-path", path.join(crate_dir, "Cargo.toml"),
      "--target", triple, "--target-dir", cargo_dir,
      "--profile", profile
    }, {envs = {
      CARGO_ENCODED_RUSTFLAGS = "-Ctarget-feature=+crt-static",
      -- Both halves must share the DLL, not independent librime runtimes.
      LIBRIME_SYS_SDK_DIR = target:pkg("weasel-librime-sdk"):installdir()
    }})
    local built = path.join(cargo_dir, triple, profile_dir, "weasel_core.lib")
    local output = target:targetfile()
    if not os.isfile(output) or os.mtime(built) > os.mtime(output) then
      os.mkdir(path.directory(output))
      os.cp(built, output)
    end
  end)
  -- Built only when a native consumer needs the static library.
  set_default(false)
target_end()

rule("weasel.link-rust-style")
  after_load(function (target)
    -- A Cargo-built archive has no Xmake source batch. Link the artifact
    -- explicitly rather than relying on inference from a native C++ target.
    local rust = assert(target:dep("weasel_core"))
    target:add("links", path.absolute(rust:targetfile()))
    target:add("syslinks", "ntdll", "userenv", "ws2_32", "dbghelp", "synchronization")
  end)
rule_end()
