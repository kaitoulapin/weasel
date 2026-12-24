-- Build a Cargo static archive for a native C++ target. Each Xmake target
-- owns its Cargo output directory; both crates share the workspace lockfile.
function build(target, crate, features)
  import("lib.detect.find_tool")
  local cargo = assert(find_tool("cargo"), "install Rust with rustup (Cargo is required)")
  import("windows_arch", {rootdir = path.join(os.projectdir(), "xmake", "windows")})
  local triple = windows_arch.rust_triple(target:arch())
  local profile = is_mode("debug") and "dev" or "release"
  local profile_dir = profile == "dev" and "debug" or profile
  local cargo_dir = path.join(target:objectdir(), "cargo")
  local manifest = path.join(os.projectdir(), "weasel-rs", crate, "Cargo.toml")
  local envs = table.join(target:toolchain("msvc"):runenvs(), {
    CARGO_ENCODED_RUSTFLAGS = "-Ctarget-feature=+crt-static"
  })
  local sdk = target:pkg("weasel-librime-sdk")
  if sdk then
    envs.LIBRIME_SYS_SDK_DIR = sdk:installdir()
  end
  local args = {
    "build", "--locked", "--lib", "--manifest-path", manifest,
    "--target", triple, "--target-dir", cargo_dir, "--profile", profile
  }
  if features then
    table.join2(args, {"--features", features})
  end
  os.execv(cargo.program, args, {envs = envs})
  local built = path.join(cargo_dir, triple, profile_dir, crate:gsub("%-", "_") .. ".lib")
  local output = target:targetfile()
  if not os.isfile(output) or os.mtime(built) > os.mtime(output) then
    os.mkdir(path.directory(output))
    os.cp(built, output)
  end
end

function link(target, dependency)
  -- A Cargo-built archive has no Xmake source batch; give the linker the
  -- explicit artifact and the Windows libraries used by Rust's std.
  local rust = assert(target:dep(dependency))
  target:add("links", path.absolute(rust:targetfile()))
  target:add("syslinks", "ntdll", "userenv", "ws2_32", "dbghelp", "synchronization")
end
