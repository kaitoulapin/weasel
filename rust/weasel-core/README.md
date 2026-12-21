# Weasel Core

The x86 and x64 Xmake builds use Cargo to build this internal Rust static library.
Install Cargo and the Rust MSVC target for the selected architecture:
`i686-pc-windows-msvc` or `x86_64-pc-windows-msvc`.

- `src/style/` owns typed style lookup, colors, font fallback and layout normalization.
  It has no Windows, librime or third-party dependencies.
- `src/ffi/style.rs` exposes the style resolver through a private C ABI. C++ owns the Rime config, UIStyle, and all buffers
  at the call boundary. The existing Boost IPC layout remains unchanged.

Run the Rust unit tests with `cargo test --manifest-path rust/weasel-core/Cargo.toml --locked`.
Run the legacy comparison with `xmake build TestRustStyle` and
`xmake run TestRustStyle`.

MSBuild retains the C++ implementation. Xmake can select it explicitly with
`xmake f --rust_style=n` when Cargo or a supported Rust Windows target is unavailable.

## Local Deployer experiment

The Rust build currently expects the unpublished API checkout at
../librime-rs-xbuild relative to the Weasel repository root. Xmake supplies
its own librime SDK to Cargo so the C++ and Rust paths use the same DLL.
The five /dict verbs and the workspace work in /deploy and /install use
the Rust headless lifecycle. First-run dialogs, Server IPC, and /sync still
use the native implementation.
