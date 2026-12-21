# Weasel settings UI

The experimental Windows x64 settings application is separate from
`WeaselDeployer.exe`. It keeps the old installer and tray entry points intact.

```powershell
xmake build weasel-config-ui
.\output\weasel-config-ui.exe
```

For the installed profile, place `weasel-config-ui.exe` and `weasel-config.exe`
beside the matching `rime.dll` and `data` directory in the installation.
The UI launches only the sibling CLI, never a copy on PATH. Files and arguments
are passed directly to the process; there is no shell. An ordinary
`xmake build` does not build the experimental GPUI application.

- **Overview:** redeploy and synchronize user data.
- **Input schemes:** enable schemes, reorder the switcher, and apply once.
- **Appearance:** select independent light and dark candidate-window themes.
- **Dictionaries:** explicitly load the list, back up a dictionary, or export
  it to a text file using the native save dialog. For import and restore,
  continue using [the CLI](CONFIG-CLI.md).

Opening the window does not touch the profile. Commands run off the UI thread
with progress and errors shown in the window. The UI does not take a
maintenance lock itself: the CLI owns maintenance, including during reads
that require access to the profile. Do not use the experimental UI against an
installed profile until the two executables come from the same build.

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

All sidebar entries use embedded [Microsoft Fluent System Icons](rust/weasel-config-ui/assets/fluent/README.md).
Action icons stay monochrome, as do all icons when a contrast
theme is active. The navigation states use the secondary and tertiary
[WinUI subtle fills](https://github.com/microsoft/microsoft-ui-xaml/blob/main/controls/dev/NavigationView/NavigationView_themeresources.xaml)
over the window background rather than a solid gray.

There is no new installer wiring and no x86 UI target yet.
