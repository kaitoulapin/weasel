# Windows system colors

A color in a `preset_color_schemes` entry can be a hex/decimal literal or a
Windows color reference. For example:

```yaml
preset_color_schemes:
  fluent_light:
    name: "Fluent Light"
    color_format: rgba
    back_color: 0xf9f9f9ff
    text_color: 0x1a1a1aff
    border_color: 0xe0e0e0ff
    hilited_mark_color: system.accent
    hilited_candidate_back_color: 0xeaeaeaff
    hilited_candidate_text_color: 0x1a1a1aff
```

- `system.accent`
- `system.accent_light1`, `system.accent_light2`, `system.accent_light3`
- `system.accent_dark1`, `system.accent_dark2`, `system.accent_dark3`
- `system.foreground` and `system.background`

References are case-sensitive and independent of `color_format`. The color
and its alpha come from Windows, not from the YAML encoding. Use a contrasting
text color when setting the background; Weasel does not automatically choose
a contrasting color for a custom pairing.

Deploy once when adding or editing the YAML. Afterward Weasel resolves these
references at runtime and refreshes active themes when Windows reports
a color change. Literal colors and the usual per-field fallback rules are
unchanged. When the WinRT palette is unavailable (e.g. Windows 8.1), accents
fall back to the Win32 highlight color and foreground/background fall back
to the Win32 window text/background colors.

See [Windows UIColorType](https://learn.microsoft.com/uwp/api/windows.ui.viewmanagement.uicolortype).
