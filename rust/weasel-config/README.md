# Weasel configuration library

The Windows `config-api` feature exposes typed, blocking configuration methods
on `Config`. The GUI and terminal are adapters over the same API; it does not
spawn programs or interpret command output. Call it off the UI thread. The
library resolves the installed profile on demand and holds the maintenance
locks through librime shutdown and server resume.

This internal crate also owns the maintenance IPC and the weasel-config.exe
entry point. Settings links the library directly.

See [configuration CLI](../../docs/config-cli.md) for commands and [build instructions](../../docs/install.md).

The crate uses the published rime-api-xbuild package.
Xmake supplies its librime SDK to Cargo so that the native
and Rust targets use the same DLL. The separate weasel-core crate owns style
resolution and does not depend on librime.
