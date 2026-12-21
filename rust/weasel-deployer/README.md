# Weasel Deployer

This internal crate owns the deployment operations, maintenance IPC and Rust
entry points for WeaselDeployer.exe and weasel-deploy.exe. The legacy dialogs
and Win32 resources remain in the top-level WeaselDeployer directory.

See ../../DEPLOY-CLI.md for commands and Xmake build instructions.

The crate currently expects the local librime-rs-xbuild checkout beside the
Weasel repository. Xmake supplies its librime SDK to Cargo so that the native
and Rust targets use the same DLL. The separate weasel-core crate owns style
resolution and does not depend on librime.
