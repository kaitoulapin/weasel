# Weasel Core

The x86, x64 and ARM64 Xmake builds use Cargo to build this internal Rust library.
Install Cargo and the Rust MSVC target for the selected architecture:
`i686-pc-windows-msvc`, `x86_64-pc-windows-msvc` or `aarch64-pc-windows-msvc`.

- `src/style/` owns typed style lookup, colors, font fallback and layout normalization.
  It has no Windows, librime or third-party dependencies.
- The Rust engine uses the typed style API directly; the legacy style comparison
  fixture uses `src/ffi/style.rs` and its private C ABI. C++ owns fixture
  configuration, UIStyle and all buffers at that boundary.
- `src/candidate/`, `src/archive.rs` and `src/ffi/` provide shared candidate
  values, the compatible IPC archive codec and native adapters. The original
  Boost wire layout remains unchanged; Boost is only a test reference.

Run the Rust unit tests with `cargo test --manifest-path weasel-rs/weasel-core/Cargo.toml --locked`.
Run the legacy comparison with `xmake build test-rust-style` and
`xmake run test-rust-style`.

This branch requires the Rust-backed style implementation. Native-only builds
are maintained on other branches.
