target("benchmark-ipc-priority-client")
  set_kind("binary")
  set_default(false)
  add_files("priority_client.cc")
  add_deps("weasel_server_test_native")
  add_rules("weasel.cxx", {bridge = "ipc_test_client"})
  add_rules("subcmd", "weasel.link-rust-server-test")

-- Keep the advisory benchmark on the same SDK and MSVC environment as the
-- production server; never depend on credentials or the installed IME.
target("weasel-server-priority-bench")
  set_kind("phony")
  set_default(false)
  add_deps("benchmark-ipc-priority-client", {inherit = false})
  add_packages("weasel-librime-sdk", "weasel-winsparkle-sdk")
  on_build(function(target)
    import("lib.detect.find_tool")
    local root = os.projectdir()
    import("windows_arch", {rootdir = path.join(root, "xmake", "windows")})
    import("version", {rootdir = path.join(root, "xmake", "version")})
    local cargo = assert(find_tool("cargo"), "install Rust with rustup (Cargo is required)")
    local sdk = assert(target:pkg("weasel-librime-sdk"))
    local sparkle = assert(target:pkg("weasel-winsparkle-sdk"))
    local product
    for _, define in ipairs(version.defines(root)) do
      product = product or define:match("^PRODUCT_VERSION=(.+)$")
    end
    os.execv(cargo.program, {"test", "--locked", "--manifest-path",
      path.join(root, "weasel-rs", "weasel-server", "Cargo.toml"),
      "--target", windows_arch.rust_triple(target:arch()),
      "--target-dir", path.absolute(path.join(target:objectdir(), "server-cargo")),
      "--profile", "release", "--features", "desktop-host,independent-rendering,tsf-diagnostics",
      "--lib", "input_actor_priority_under_contention", "--", "--ignored", "--nocapture", "--test-threads=1"},
      {envs = table.join(target:toolchain("msvc"):runenvs(), {
        CARGO_ENCODED_RUSTFLAGS = "-Ctarget-feature=+crt-static",
        LIBRIME_SYS_SDK_DIR = sdk:installdir(),
        WEASEL_WINSPARKLE_SDK_DIR = sparkle:installdir(),
        WEASEL_BUILD_VERSION = assert(product),
        WEASEL_BENCH_NATIVE_CLIENT = path.absolute(assert(target:dep("benchmark-ipc-priority-client")):targetfile())
      })})
  end)
target_end()