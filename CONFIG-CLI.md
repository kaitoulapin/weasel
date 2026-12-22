# Weasel configuration CLI

For the experimental graphical app, see [Weasel settings UI](CONFIG-UI.md).

Build with Xmake (this branch requires the Rust MSVC toolchain):

```powershell
xmake build weasel-config
.\output\weasel-config.exe --help
```

For x86 the executable is staged under `output\Win32`. For actual deployment,
put it beside the matching `rime.dll` in the Weasel installation, which also
provides the adjacent `data` directory. It uses the installed Weasel user
directory (`RimeUserDir` from the current user's registry, or
`%APPDATA%\Rime`).

```text
weasel-config deploy
weasel-config sync
weasel-config dict list
weasel-config dict backup <name>
weasel-config dict restore <snapshot>
weasel-config dict export <name> <file>
weasel-config dict import <name> <file>
weasel-config schema list
weasel-config schema selected
weasel-config schema show <id>
weasel-config schema hotkeys
weasel-config schema set <id> [id...]
weasel-config theme list
weasel-config theme show
weasel-config theme set light <id>
weasel-config theme set dark <id>
weasel-config theme color list <id>
weasel-config theme color get <id> <key>
weasel-config theme color set <id> <key> <value>
weasel-config style list
weasel-config style get <key>
weasel-config style set <key> <value>
weasel-config folder path <user|program|log>
weasel-config folder open <user|program|log>
weasel-config maintenance enter
weasel-config maintenance leave
weasel-config maintenance run -- <program> [arguments...]
```

Theme and scheme lists align columns in a terminal. Redirected output keeps
one tab between the ID and display name (TSV).

Schema selection replaces the enabled list in the given order; it does not
select a scheme in the current input session. Theme selection changes only
the specified global light or dark preset. Both setters apply their changes
before the service is resumed.

`schema show` prints the installed scheme's name, enabled state, author and
description; `schema hotkeys` displays the configured switcher shortcuts.
Redirected scheme details use TSV with escaped newlines, tabs and backslashes.

`theme color list` reports the preset's color format followed by its 22
configured color fields; `get` prints a single field. `(inherited)` means the
field is unset and the native renderer determines its fallback. Use the preset's
original channel order or a dynamic system color, for example:

```text
weasel-config theme color list win11_light
weasel-config theme color get win11_light hilited_mark_color
weasel-config theme color set win11_light hilited_mark_color system.accent_dark1
weasel-config theme color set win11_light back_color 0xF9F9F9
```

The last command is suitable for an ABGR preset. Each set writes just the named
field under its existing preset in weasel.custom.yaml and deploys it; it does
not modify global style or either selected theme slot. Queries for scheme
details, hotkeys and preset colors do not enter maintenance. No preview window
or rendering DLL is required by the CLI.

Global style is separate from presets. Use the full YAML key exactly as
displayed by `style list`, for example:

```text
weasel-config style get style/font_point
weasel-config style set style/font_point 16
weasel-config style set style/layout/type horizontal
weasel-config style set style/font_face "Microsoft YaHei"
```

The 44 supported fields use the same validation and maintenance transaction
as the GUI. A set patches one field, not the preset colors or theme selection.
Queries do not pause input. An unset field is reported as `(inherited)`;
redirected lists use TSV with escaped backslashes, tabs and newlines.

`folder path` prints the resolved directory without creating or opening it.
`folder open` opens it in File Explorer and creates a missing user or log
directory if necessary. Neither operation enters maintenance mode.

`dict list` only reads directory entries; it does not open any databases or
pause Weasel. Other dictionary commands, configuration, deployment and sync
hold Weasel's maintenance mutex and request a resume when they finish. The manual operations require
a running Weasel service. Keep the terminal running `maintenance enter` open:
the existing server uses that process's mutex to stay paused. Press Ctrl+C in
that terminal or run `maintenance leave` in another terminal to request a
resume. An acknowledgement confirms receipt, not a queried server state. Use `maintenance run` when scripting an external executable:
the wrapper attempts to resume the service even if the child fails, and normally
returns the child's exit code. Do not invoke another Weasel deployer from the
child: the wrapper already holds the lock. A forced termination of the wrapper
can prevent cleanup; use `maintenance leave` afterward.

The installer bundles the CLI matching the architecture of the installed
server and rime.dll. The tray and TSF menu deployment and synchronization
actions, and redeployment after changing installation options, start the CLI
directly without opening a console. All installations, including upgrades and
silent installs, deploy directly with the same CLI. No scheme or theme wizard
runs; users can configure them separately in Settings. The old /install
command also performs deployment only. The original configuration dialogs
remain available on explicit request for packages without GPUI.


For a release, edit VERSION at the repository root and run xmake sync-version
to update the internal Cargo packages and rust/Cargo.lock. Normal builds
reject version drift and do not rewrite the manifest. Xmake adds the Git
build count and revision to the EXE version, not to the Cargo package version.

The Rust implementation and both Rust executable entry points live in
rust/weasel-config. The C++ dialogs and their resources still live in
WeaselDeployer. rust/weasel-core contains the shared style logic; building
that crate alone does not link librime or build either executable.

Run the workspace tests (with a matching librime SDK available to Cargo):

    cargo test --manifest-path rust/Cargo.toml --locked --workspace --features weasel-config/deploy-cli
