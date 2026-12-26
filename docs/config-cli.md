# Weasel configuration CLI

For the experimental graphical app, see [Weasel settings UI](config-ui.md).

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
weasel-config experimental independent-rendering get
weasel-config experimental independent-rendering set <true|false>
weasel-config experimental renderer-priority get
weasel-config experimental renderer-priority set <normal|above-normal|high>
weasel-config experimental disable-render-fallback get
weasel-config experimental disable-render-fallback set <true|false>
weasel-config experimental status
weasel-config experimental render-backend get
weasel-config experimental render-backend set <d2d|vello>
weasel-config experimental vello-gpu-backend get
weasel-config experimental vello-gpu-backend set <auto|dx12|vulkan>
weasel-config folder path <user|program|log>
weasel-config folder open <user|program|log>
weasel-config user-dir get
weasel-config user-dir set <absolute-path>
weasel-config user-dir reset
weasel-config language get
weasel-config language effective
weasel-config language set <system|en-US|zh-Hans|zh-Hant|ja-JP|ko-KR>
weasel-config language reset
weasel-config update status
weasel-config update enable
weasel-config update disable
weasel-config update channel get
weasel-config update channel set <release|testing>
weasel-config input-toggle get
weasel-config input-toggle set <ascii|ime>
weasel-config profile list
weasel-config profile enable [--language hans|hant|hongkong|macau|singapore]
weasel-config profile disable [--remove-language]
weasel-config profile migrate [--dry-run]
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

The user directory and display language are per-user Weasel preferences.
`user-dir set` writes only the custom directory path, without copying or
creating files. `reset` restores the default APPDATA directory. Restart
WeaselServer before deploying or typing with the changed directory. Existing
data stays in its original location.
`language get` reports the saved preference (`system` when absent);
`language effective` reports the resolved UI language. `language set system`
and `language reset` restore automatic selection. Restart the application
to see the new language. Japanese and Korean apply to Config UI; native
Windows resources still only have English and Chinese translations.
These commands do not register TSF components, elevate permissions, or
change Windows' own display language.

Automatic update checks use the existing WinSparkle per-user preference.
`update status` prints `enabled` or `disabled`; `enable` and `disable` save
the preference without downloading updates or entering maintenance mode.
Restart WeaselServer to apply the new setting.
The update channel replaces the old WeaselSetup /release and /testing
options. It controls the feed used at the next manual check for updates,
not whether automatic checking is enabled. Release is the default.

The input-toggle command replaces the old WeaselSetup /toggleascii and
/toggleime options. ASCII (the upstream default) toggles Rime's ASCII mode
while keeping the TSF keyboard open. IME opens/closes the TSF keyboard
instead, so a closed keyboard passes keys to the host application. This is
a compatibility preference for the Windows keyboard open/close event
(usually Ctrl+Space), not an input-schema hotkey. Refocus the application
after changing it; no deployment or restart is required.

System-level TSF registration is exposed through the configuration CLI:

```powershell
weasel-config setup install --language singapore
weasel-config setup uninstall
```

These operations request administrator permission if necessary through the
statically linked native registration module. They register/unregister the TSF system DLLs
and manage the current user's input profile, not the installed application
files. Use the installer/uninstaller for ordinary installation and removal.
The installer invokes these commands directly without opening a second dialog.

The experimental `profile` commands manage Windows input profiles, not Rime
schemas. They do not start librime or enter maintenance. The CLI calls the
system Windows PowerShell International module using an embedded command, not
an external script. This is required to preserve exact preferred-language
tags (for example `zh-Hans-SG` and `zh-Hant-TW`) rather than the grouping
chosen by the older InstallLayoutOrTip API. Installer migration and
uninstall cleanup are embedded in the CLI at compile time.
No separate PowerShell script is installed.

`profile list` prints the configured language tags, TIPs in their existing
order, and explicit default override. `enable` defaults to the installer
profile. With an explicit `--language` it can add that exact preferred language
if missing. Windows may merge multiple Chinese regional variants of the same
script into the existing preferred language. If the requested tag is absent
but a conflicting Chinese language is already present, the command refuses
before writing. Change the preferred language in Windows Settings first.
The matching TSF component must already be registered.
`disable` removes current-user Weasel TIPs; if Weasel is the last method in
a language, it refuses unless `--remove-language` is specified. It never
removes all languages.

`profile migrate --dry-run` shows proposed legacy IMM replacements without
writing. The actual migration replaces enabled tips in the same language
entry and preserves their order. Machine-wide registration runs in the CLI's native static library; installer-specific profile
migration and cleanup use the dedicated CLI operations. Mutations verify the resulting language list, TIP
order and default override, and report mismatches.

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
runs; users can configure them separately in Settings. The former Deployer
and its legacy slash commands have been retired.


For a release, edit VERSION at the repository root and run xmake sync-version
to update the internal Cargo packages and weasel-rs/Cargo.lock. Normal builds
reject version drift and do not rewrite the manifest. Xmake adds the Git
build count and revision to the EXE version, not to the Cargo package version.

The Rust configuration library and CLI entry point live in weasel-rs/weasel-config.
The Settings UI uses the same library directly. weasel-rs/weasel-core contains the
shared style logic; building that crate alone does not link librime.

Run the workspace tests (with a matching librime SDK available to Cargo):

    cargo test --manifest-path weasel-rs/Cargo.toml --locked --workspace --features weasel-config/deploy-cli

The Rabbit experimental renderer preference is the same setting as the
Experimental features page. The default is `d2d`. A Vello-enabled build
accepts `weasel-config experimental render-backend set vello`; other builds
do not expose the Experimental page or CLI subcommand. Both CLI and UI write only
`experimental/render_backend` in `rabbit.custom.yaml` and redeploy the
frontend, leaving upstream custom settings unchanged. Vello GPU API selection
uses `experimental/vello_gpu_backend` in the same patch; the default is `auto`.
Selecting `dx12` or `vulkan` restricts the Vello device to that API. A build
without Vello rejects the experimental subcommand at argument parsing. The GPU preference is preserved when
Direct2D is selected. Independent Direct2D provides its own device preference:
`weasel-config experimental d2d-device-preference set gpu-first` (default) or
`cpu-first` (WARP first); either may try the other device if initialization fails.
The setting is stored separately as `experimental/d2d_device_preference` and
never changes the legacy in-process WARP-first path.
The independent renderer process priority is stored as
`experimental/renderer_priority` (normal, above_normal, high). Above Normal is
the default; the independent renderer restarts automatically to apply it. Realtime is deliberately not supported.
The actual Windows process class is reported by `experimental status`.
Independent-rendering builds expose both toggles. Enable independent rendering
first, then select `d2d` or `vello`. Disable render fallback is optional and
off by default; it suppresses candidate drawing if an independent frame is
not available. The `status` command reports the actual last presented backend.
