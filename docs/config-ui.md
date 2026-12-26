# Weasel settings UI

The Xmake installer bundles Weasel Settings on native x64 Windows 10 1903
(Build 18362) or later. Windows 10 runtime compatibility awaits real-machine
validation; Windows 11 has been tested.
Installation deploys the default or existing user configuration without
opening Settings. Configure input schemes and themes whenever needed after
installation.
It also includes the verified native plum-rs release (rime-install.exe)
for the installed Windows architecture. **Get more schemes** opens its
interactive package selection in a separate terminal. When it exits,
Settings refreshes the scheme list without discarding unsaved selections.
Enable new schemes and apply to deploy them.
For local development, xmake build rime-install downloads the selected
architecture. 7-Zip is only a build-time tool for debug-symbol archives
and installer verification; it is not needed by installed Weasel.
The tray, TSF language-bar and Start menu Settings entries open the
configuration panel directly, preserving the current page on activation.
Input Schemes and Appearance entries in both menus open their respective
pages. Dictionary entries open the Dictionaries page directly. The old Deployer
and its dialogs are retired. Local builds without Settings hide the unavailable
settings entries.

```powershell
xmake build weasel-config-ui
.\output\weasel-config-ui.exe
```

For the installed profile, place `weasel-config-ui.exe` beside the matching
`rime.dll` and the installation's `data` directory. The preview captures typed, immutable configuration through the safe `rime-api` crate in `weasel-config`.
The platform library receives only a resolved style, sample candidate content, status, and renderer preference.
The candidate preview is implemented in Rust and uses the same
render and platform libraries as the input frontend. It runs in the
settings process without a native C++ preview archive or extra process. Xmake stages the DLL and
OpenCC data from its SDK and the bundled scheme installer from plum-rs.
No configuration CLI executable is required: the UI links the
`weasel-config` Rust library directly. Ordinary x64 or ARM64 `xmake build` also builds
Settings. Run the UI tests with
`xmake build weasel-config-ui-test`, which also exercises real preview creation and configuration.

- **Maintenance:** redeploy and synchronize user data, open folders, and change the user data directory or display language. Changing the directory never moves user data; restart Weasel before using it. Display language takes effect after restarting Settings. The automatic check for updates switch shares the WinSparkle preference; restart Weasel to apply changes.
- **Input schemes:** enable schemes, reorder the switcher, and apply once.
  **Revert changes** appears only for unsaved selections or ordering changes and restores the last saved list without redeploying.
- **Appearance:** use the sun and moon buttons next to a preset to select light and dark candidate-window themes. Apply both changes from the page header, or use **Revert changes** to discard both draft selections.
  Open a preset's editor to change its color fields with native live preview. The
  top-right segments switch between **Color scheme** and **Style settings**.
  Color changes only patch that preset. Global style changes patch the top-level
  style settings, affecting all presets and schemes unless a scheme overrides
  them. Layout, fonts (editable font definitions and point sizes), labels, and
  interaction options are available here. The selected preset is used for the
  preview. Each tab has a separate draft, with a dot indicating pending changes;
  Apply and Revert affect the currently selected tab only. Both text editors
  support mouse drag selection, Shift and Ctrl cursor navigation, standard
  clipboard shortcuts, and Ctrl+Z/Ctrl+Y (or Ctrl+Shift+Z) for undo and redo.
  Undo/redo affects the currently edited value, not previously applied changes.
- **Experimental features:** choose the Rabbit candidate-window rendering
  backend (Direct2D or Vello, if compiled in). The selection is saved to
  `rabbit.custom.yaml` and only the Rabbit frontend configuration is compiled. The running service reloads renderer preferences without stopping Rime or replacing input sessions.
  Vello offers a second choice of Automatic, Direct3D 12 or Vulkan; it is
  disabled when Direct2D is selected. Unsupported rendering or GPU initialization
  failure falls back to Direct2D. The theme preview reads
  the same compiled Rabbit configuration.
- **Dictionaries:** the list loads when you open the page and can also be
  refreshed manually. Use the actions next to a dictionary to back it up,
  export a text table, or import a text table into it. Use **Merge snapshot**
  in the header to merge into the dictionary named by the snapshot, without
  selecting a dictionary first. The file dialogs filter for tables or snapshots,
  and exports suggest `<dictionary>_export.txt`. File pickers do not pause
  input. Successful backups and exports offer **Show in File Explorer**.

The UI uses embedded Project Fluent catalogs for English, Simplified Chinese,
Traditional Chinese, Japanese, and Korean. It follows Weasel's existing language
setting first, then the Windows display language; unsupported languages fall
back to English. For local testing or an explicit UI-only override, set
WEASEL_CONFIG_UI_LANG to en-US, zh-Hans, zh-Hant, ja-JP, or ko-KR before
starting Settings. The scheme installer follows the same locale unless
PLUM_LANG is explicitly set.
Restart Settings after changing the language. Schema and theme names come from
the profile and are not translated by the app.

Opening the window does not touch the profile. Operations run off the UI
thread. Refreshing the dictionary list does not take maintenance locks or
pause input. Operations that use librime share the CLI's maintenance
transaction and release both locks before the server resumes. The window
does not close while an operation is in progress.

Long lists have a draggable scrollbar that appears only when content overflows.
The sidebar and page header stay fixed while the list scrolls.

The sidebar and settings cards follow the structure of
[Fluent's left navigation](https://learn.microsoft.com/en-us/windows/apps/design/controls/navigationview).
The UI follows Windows light/dark appearance independently of the candidate
window themes. On Windows 11 22H2 and later, the window uses native
[Mica](https://learn.microsoft.com/en-us/windows/apps/design/style/mica) behind
the sidebar and a lightly tinted content pane; setting cards keep their own
solid backgrounds. Earlier Windows builds use the solid theme background.
Windows controls when to show Mica or its solid fallback, such as when
transparency effects are disabled.

The navigation indicator follows the Windows accent palette (Dark 1 in light
mode, Light 2 in dark mode). Buttons and focus indicators use a readable shade
of the same accent. Contrast themes use Windows window, text, and highlight
colors instead of Mica in the client area. System color changes refresh an
open window without deployment or restart.

All sidebar entries use embedded [Microsoft Fluent System Icons](../weasel-rs/weasel-config-ui/assets/fluent/README.md).
Action icons stay monochrome, as do all icons when a contrast
theme is active. The navigation states use the secondary and tertiary
[WinUI subtle fills](https://github.com/microsoft/microsoft-ui-xaml/blob/main/controls/dev/NavigationView/NavigationView_themeresources.xaml)
over the window background rather than a solid gray.

Launch the settings window directly on any page:

```powershell
weasel-config-ui.exe --page maintenance
weasel-config-ui.exe --page schemes
weasel-config-ui.exe --page themes
weasel-config-ui.exe --page dictionaries
```

Settings runs as a single instance per Windows session. On the first launch,
no arguments (or an unrecognized page) open Maintenance. Subsequent launches
activate the existing window; valid --page arguments navigate it to that page.
If a configuration operation is in progress, navigation waits for it to finish.
Launching without arguments preserves the current page and unsaved edits.


### Preview pixel regression

The migration from `9cd4240` was compared on the same Windows x64 machine
and identical DPI/font settings using the real Direct2D composition back
buffer after EndDraw, before Present. Alpha is retained; the test-only
feature is never used by the installer. Every case compares the 22 resolved
theme colors, frame extent and every premultiplied BGRA byte.

| Fixture | Extent | Different BGRA bytes |
| --- | --- | ---: |
| Horizontal | 832 × 202 | 0 |
| Vertical | 356 × 446 | 0 |
| Vertical text | 461 × 350 | 0 |
| Inline preedit | 832 × 141 | 0 |
| Vertical without shadow | 300 × 386 | 0 |
| Unknown layout spelling (legacy fallback) | 300 × 386 | 0 |

The safe API migration was also compared against these six reference frames;
all six matched byte-for-byte without recording new baselines.

The baseline files remain under `build/preview-parity`. With the same SDK,
Cargo target/profile, font files, DPI and GPU driver, run
`cargo test -p weasel-config-ui --features preview-pixel-test --release preview_backbuffer_parity -- --ignored --nocapture`
from the Rust workspace with `WEASEL_PREVIEW_PARITY` set to that directory
and the normal SDK runtime environment. The fixture records a reference
only when explicitly run with `WEASEL_PREVIEW_RECORD=1`. Desktop composite
capture is not assumed to work on a locked session.
