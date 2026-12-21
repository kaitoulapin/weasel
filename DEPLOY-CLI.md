# Weasel deployment CLI

Build with Xmake (this branch requires the Rust MSVC toolchain):

```powershell
xmake build weasel-deploy
.\output\weasel-deploy.exe --help
```

For x86 the executable is staged under `output\Win32`. For actual deployment,
put it beside the matching `rime.dll` in the Weasel installation, which also
provides the adjacent `data` directory. It uses the installed Weasel user
directory (`RimeUserDir` from the current user's registry, or
`%APPDATA%\Rime`).

```text
weasel-deploy deploy
weasel-deploy sync
weasel-deploy dict list
weasel-deploy dict backup <name>
weasel-deploy dict restore <snapshot>
weasel-deploy dict export <name> <file>
weasel-deploy dict import <name> <file>
weasel-deploy maintenance enter
weasel-deploy maintenance leave
weasel-deploy maintenance run -- <program> [arguments...]
```

Deploy, sync, and dictionary commands hold Weasel's maintenance mutex and
automatically request a resume when they finish. The manual operations require
a running Weasel service. Keep the terminal running `maintenance enter` open:
the existing server uses that process's mutex to stay paused. Press Ctrl+C in
that terminal or run `maintenance leave` in another terminal to request a
resume. An acknowledgement confirms receipt, not a queried server state. Use `maintenance run` when scripting an external executable:
the wrapper attempts to resume the service even if the child fails, and normally
returns the child's exit code. Do not invoke another Weasel deployer from the
child: the wrapper already holds the lock. A forced termination of the wrapper
can prevent cleanup; use `maintenance leave` afterward.

`WeaselDeployer.exe`, including `/install`, the configuration dialogs,
and the legacy switches, remains the entry point used by the installer and
tray. The standalone CLI has no setup wizard.


For a release, edit VERSION at the repository root and run xmake sync-version
to update both internal Cargo packages and rust/Cargo.lock. Normal builds
reject version drift and do not rewrite the manifest. Xmake adds the Git
build count and revision to the EXE version, not to the Cargo package version.

The Rust implementation and both Rust executable entry points live in
rust/weasel-deployer. The C++ dialogs and their resources still live in
WeaselDeployer. rust/weasel-core contains the shared style logic; building
that crate alone does not link librime or build either executable.

Run the workspace tests (with a matching librime SDK available to Cargo):

    cargo test --manifest-path rust/Cargo.toml --locked --workspace --features weasel-deployer/deploy-cli
