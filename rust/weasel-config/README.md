# Weasel configuration library

The Windows `config-api` feature exposes typed, blocking configuration methods
on `Config`. The GUI and terminal are adapters over the same API; it does not
spawn programs or interpret command output. Call it off the UI thread. The
library resolves the installed profile on demand and holds the maintenance
locks through librime shutdown and server resume.

This internal crate also owns the maintenance IPC and Rust
entry points for WeaselDeployer.exe and weasel-config.exe. The legacy dialogs
and Win32 resources remain in the top-level WeaselDeployer directory.

See ../../CONFIG-CLI.md for commands and Xmake build instructions.

The crate currently expects the local librime-rs-xbuild checkout beside the
Weasel repository. Xmake supplies its librime SDK to Cargo so that the native
and Rust targets use the same DLL. The separate weasel-core crate owns style
resolution and does not depend on librime.
