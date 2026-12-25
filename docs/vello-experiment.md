# Experimental Vello candidate renderer

Vello is an opt-in **visual prototype**. Direct2D remains the default.
The runtime selects Vello when built with the optional Cargo feature and the Rabbit preference requests it. The strict `WEASEL_RENDER_BACKEND=vello` override remains available for visual fixtures. No IPC protocol or installation registration is changed.

```mermaid
flowchart LR
    A[Candidate frame and scene] --> B[weasel-render]
    A --> C[DirectWrite layout]
    C --> D[Platform glyph runs and font data]
    D --> B
    B --> E[Vello GPU texture]
    E --> F[BGRA readback]
    F --> G[Existing D2D / DComp presentation]
```

- DirectWrite still selects fonts, shapes glyphs and measures candidate
  layout. The prototype draws those glyph positions with Vello, including
  color emoji. The existing scene carries all selection, text and geometry.
- The renderer uses safe Rust; COM font data capture is restricted to
  `weasel-platform`. Font fragments are released with RAII.
- Vello 0.12.1 uses wgpu 30. The optional dependency does not enter a
  default build. The GPUI settings renderer is not replaced.
- The current GPU-to-CPU-to-GPU presentation is intentionally temporary;
  the existing D2D/DComp host only uploads and presents Vello's pixels.
  Do not treat the fixture's wall time as a rendering benchmark.
- True vertical writing (rotated/stacked glyph orientation), arbitrary
  text decorations and multi-file font faces are not implemented in this
  prototype. A strict test override of an unsupported Vello operation fails explicitly;
  it does not silently return a Direct2D screenshot. Vertical candidate
  **lists with horizontal text** work.
- Analytical rounded-rectangle shadows and glyph antialiasing are not
  pixel-identical to Direct2D. Font simulations, variable-font axes, RTL
  offsets, DPI and device-loss handling require further validation.

## Reproduce the visual comparison (Windows x64)

```powershell
xmake f -p windows -a x64 -m release --toolchain=msvc --tests=y --vello=y -y
xmake build test-render
$root = Join-Path (Get-Location) build/vello-comparison
New-Item -ItemType Directory -Force "$root/d2d","$root/vello" | Out-Null
$env:WEASEL_RENDER_BACKEND = "d2d"
$env:WEASEL_RENDER_DUMP_DIR = "$root/d2d"
& build/windows/x64/release/test-render.exe --gtest_filter=LayoutRenderParity.MixedScriptsAndComments
$env:WEASEL_RENDER_BACKEND = "vello"
$env:WEASEL_RENDER_DUMP_DIR = "$root/vello"
& build/windows/x64/release/test-render.exe --gtest_filter=LayoutRenderParity.MixedScriptsAndComments
Remove-Item Env:WEASEL_RENDER_BACKEND,Env:WEASEL_RENDER_DUMP_DIR
```

The fixture exports eight tight BGRA premultiplied buffers per backend:
horizontal and vertical candidate lists, light and dark, plain and with
shadows/borders. Names encode variant, layout, theme and physical dimensions.
The identical layout produces dimensions 171x239, 517x74, 227x305 and
649x140; both renderers succeeded in all eight comparisons, including
Chinese, Japanese combining marks, Hangul, Latin text and color emoji.
The images differ in rasterization and shadow details, not the frame bounds.

Validation on Windows x64: Intel Core Ultra 5 125H / Intel Arc Graphics
(driver 32.0.101.8331), Rust 1.100.1, MSVC 14.44 and Xmake 3.1.3.
The experimental GPU unit test verifies transparent and premultiplied
pixels; all 7 render-crate tests and all 46 default D2D native tests pass
(two pre-existing disabled native tests). Strict Clippy passes for the
render and platform crates with Vello enabled.

## Settings and CLI

Choose the renderer from **Experimental features** in Settings, or use
`weasel-config experimental render-backend get` and
`weasel-config experimental render-backend set d2d|vello`. Both use
`experimental/render_backend` in the Rabbit user patch, never the upstream
custom file. Unavailable Vello builds cannot select it. Unsupported vertical
writing falls back to D2D for normal user requests; GPU initialization failures
disable the experimental backend until configuration reload. The strict
environment override remains intentionally failure-reporting for tests.
The settings integration adds a five-language Experimental features page,
a typed CLI get/set command, and a separate experimental configuration module.
The isolated profile test switches D2D -> Vello -> D2D without changing
weasel.custom.yaml. Eight user-selected Vello captures matched the strict Vello
captures byte-for-byte. All 24 vertical-writing frames matched D2D exactly.
The 46 default native rendering tests, 38 UI tests, 28 configuration tests,
20 CLI tests and workspace Clippy passed on Windows x64.
