# Weasel Core

The x86 and x64 Xmake builds use Cargo to build this internal Rust static library.
Install Cargo and the Rust MSVC target for the selected architecture:
`i686-pc-windows-msvc` or `x86_64-pc-windows-msvc`.

- `src/style/` owns typed style lookup, colors, font fallback and layout normalization.
  It has no Windows, librime or third-party dependencies.
- `src/ffi/style.rs` exposes the style resolver through a private C ABI. C++ owns the Rime config, UIStyle, and all buffers
  at the call boundary. The existing Boost IPC layout remains unchanged.

Run the Rust unit tests with `cargo test --manifest-path weasel-rs/weasel-core/Cargo.toml --locked`.
Run the legacy comparison with `xmake build TestRustStyle` and
`xmake run TestRustStyle`.

This branch requires the Rust-backed style implementation. Native-only builds
are maintained on other branches.
