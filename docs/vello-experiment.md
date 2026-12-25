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
    E -->|DX12 window| F[GPU premultiply and BGRA blit]
    F --> G[wgpu DirectComposition swapchain]
    E -->|Vulkan or offscreen| H[BGRA readback]
    H --> I[Existing D2D / DComp presentation]
```

- DirectWrite still selects fonts, shapes glyphs and measures candidate
  layout. The prototype draws those glyph positions with Vello, including
  color emoji. The existing scene carries all selection, text and geometry.
- The renderer uses safe Rust; COM font data capture is restricted to
  `weasel-platform`. Font fragments are released with RAII.
- Vello 0.12.1 uses wgpu 30.0.2 (latest compatible release). Its public
  device and texture types must use the same wgpu major. The renderer also
  uses pollster 1.0.3, and the same Skrifa 0.50.0 instance already used by
  Vello for OpenType variation-axis normalization. GPUI's own pollster 0.4
  and wgpu version are separate transitive dependencies. The optional
  dependencies do not enter a default build; the GPUI settings renderer
  is not replaced. All direct dependencies are added through Cargo.
- DX12 uses wgpu's public DirectComposition visual surface. A GPU render
  pass converts straight RGBA to premultiplied BGRA and writes the
  composition swapchain directly; no full-frame CPU readback or D2D upload
  occurs on this path. This is GPU-only presentation, not a single-texture
  zero-copy renderer. The existing D2D visual remains the fallback.
- Vulkan Win32 surfaces cannot use wgpu's DirectComposition visual target;
  Vulkan and offscreen pixel fixtures retain the tested GPU-to-CPU-to-GPU
  path. Vulkan external-memory and fence sharing across graphics APIs
  would require separate adapter/capability and lifetime validation.
  Do not treat fixture wall time as a rendering benchmark.
- Both vertical candidate lists and true vertical writing (left-to-right
  and right-to-left columns) work. The DirectWrite IDWriteTextRenderer1
  callbacks capture oriented runs, underline and strikethrough; its native
  ComputeGlyphOrigins API supplies positions for both horizontal and sideways
  glyphs. The same text layout and overhang origin are used for both renderers.
- Actual font axes are read from IDWriteFontFace5 and normalized by Skrifa
  in OpenType fvar order with avar mapping. Vello renders those instances,
  rather than defaulting to the unvaried font. Simulated bold and oblique
  faces use the exact DirectWrite outlines converted into Vello paths;
  COLR glyphs use DirectWrite's palette colors and layer placements.
- Multi-file font faces, simulated bitmap/SVG color glyphs without vector
  outlines, and external inline-object callbacks are not supported. A
  strict override fails explicitly rather than returning a Direct2D
  screenshot; ordinary rendering requests fall back to Direct2D.
- Analytical rounded-rectangle shadows and glyph antialiasing are not
  pixel-identical to Direct2D. More complex script coverage, DPI and
  device-loss handling require further validation.

References: [DirectWrite vertical text](https://learn.microsoft.com/en-us/windows/win32/directwrite/vertical-text)
and [ComputeGlyphOrigins](https://learn.microsoft.com/en-us/windows/win32/api/dwrite_3/nf-dwrite_3-idwritefactory4-computeglyphorigins%28dwrite_glyph_runconst_dwrite_measuring_mode_d2d1_point_2f_dwrite_matrixconst_d2d1_point_2f%29).
The generated windows-rs ComputeGlyphOrigins wrapper currently treats the
output as one point; the platform adapter calls the public COM vtable using
an initialized buffer of glyphCount entries, as required by the SDK header.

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
Set WEASEL_RENDER_DUMP_ALL=1 for all 56 frames and
WEASEL_RENDER_TEST_EXTENDED_TEXT=1 for vertical punctuation, Hebrew, combined
Japanese characters and mixed-script candidates. WEASEL_RENDER_TEST_VERTICAL_ONLY=1
restricts the fixture to true vertical writing, including fullscreen and
wrapped columns. WEASEL_RENDER_TEST_FONT_STYLES=1 selects KaiTi bold/italic,
Bahnschrift light/condensed and bold, plus color emoji fallback.

Validation on Windows x64: Intel Core Ultra 5 125H / Intel Arc Graphics
(driver 32.0.101.8331), Rust 1.100.1, MSVC 14.44 and Xmake 3.1.3.
The experimental GPU unit test verifies transparent and premultiplied
pixels and horizontal/rotated decoration rectangles; all 10 render-crate tests and all 46 default D2D native tests pass
(two pre-existing disabled native tests). Strict Clippy passes for the
render and platform crates with Vello enabled.

## Packaging

The installer and portable tasks reconfigure every architecture. Pass the
Vello option to the packaging task itself; earlier `xmake f --vello=y`
configuration does not carry over. For example:

```powershell
xmake installer --arch=x64 --flavor=ice --vello=y
xmake portable --arch=x64 --flavor=origin --vello=y
```

Both tasks default to `--vello=n`. The selected package architecture builds
Server, Settings, and CLI with matching features; TSF-only cross-architecture
builds do not compile Vello. Direct2D remains the runtime default.

## Settings and CLI

Choose the renderer from **Experimental features** in Settings, or use
`weasel-config experimental render-backend get` and
`weasel-config experimental render-backend set d2d|vello`. Both use
`experimental/render_backend` in the Rabbit user patch, never the upstream
custom file. Builds without Vello omit the Experimental page and CLI subcommand. Unsupported operations
fall back to D2D for normal user requests; GPU initialization failures
disable the experimental backend until configuration reload. The strict
environment override remains intentionally failure-reporting for tests.
The settings page also exposes **Vello GPU API** when Vello is selected:
Automatic, Direct3D 12 and Vulkan. The corresponding CLI commands are
`weasel-config experimental vello-gpu-backend get` and
`weasel-config experimental vello-gpu-backend set auto|dx12|vulkan`.
The independent `experimental/vello_gpu_backend` preference defaults to
`auto` and is written only to `rabbit.custom.yaml`. Changing renderer does
not erase that preference. Explicit GPU API choices restrict the wgpu
instance to that backend, even if the debug `WGPU_BACKEND` environment
variable requests another API; Automatic can use either API and honors the
debug override. A missing adapter or GPU initialization error falls back
to Direct2D (strict test overrides fail instead). Changing the GPU API
creates a fresh GPU owner on the next draw, after releasing the old one.
No process-wide environment variables are changed.

The settings integration adds a five-language Experimental features page,
a typed CLI get/set command, and a separate experimental configuration module.
The isolated profile test switches D2D -> Vello -> D2D without changing
weasel.custom.yaml. Eight user-selected Vello captures matched the strict Vello
captures byte-for-byte. True vertical writing now renders directly through
Vello instead of using the earlier Direct2D fallback.
The 46 default native rendering tests, 38 UI tests, 28 configuration tests,
20 CLI tests and workspace Clippy passed on Windows x64.

GPU selection regression (Windows x64, Intel Arc Graphics): forced DX12 and
Vulkan each rendered eight real frames with exact pixel equality to their
respective pre-selection baselines. The optional test fixture
WEASEL_RENDER_TEST_GPU_SWITCH exercises Vulkan -> DX12 -> Vulkan -> DX12
-> Vulkan on the same native candidate window. A deliberately unavailable
Automatic GPU API (WGPU_BACKEND=gl) falls back to Direct2D; all 56 full
fixture fingerprints match Direct2D exactly. Explicit GPU settings ignore
this conflicting environment backend mask.

Vertical text regression (Windows x64, Intel Arc Graphics): D2D preserved all
56 previous ordinary frame fingerprints. Vulkan strictly rendered all 56
ordinary and 56 extended frames, with matching frame dimensions and the eight
old horizontal-only frames byte-identical. Native DirectWrite callback tests
verify upright Chinese/Japanese/Korean glyphs, rotated Latin, both column
directions, and horizontal and vertical underline/strikethrough. The Vello
GPU unit test verifies actual horizontal and rotated decoration pixels.
DX12 also strictly rendered 12 extended true-vertical frames with identical
dimensions to Vulkan (5/12 pixel-identical; rasterization differences remain).

Font-style validation uses native layout-selected Bahnschrift weight/width
axes, explicit simulated bold/oblique DirectWrite faces, and real Vello
pixels for distinct variable-font instances. Simulated Segoe UI Emoji
must retain chromatic palette layers instead of becoming monochrome.
The same candidate layout and actual coordinates are shared by D2D and
Vello; rendering and antialiasing may differ.

Final font-style regression: 56 ordinary and 56 extended style frames on
Vulkan and 12 extended vertical style frames on DX12. All 56 default D2D
fingerprints are unchanged; 55 ordinary Vello frames are byte-identical,
and one differs by one channel value of one pixel. All 46 native rendering,
27 platform, 10 Vello render-crate tests and strict Clippy/Lint passed.

## GPU-only DX12 presentation

The composition surface and GPU conversion pipeline are owned by RAII.
The native host attaches the new visual only after submitting the first
frame, restores the native visual before GPU/API changes and on failure,
and retains the active visual on resize. wgpu manages swapchain acquisition,
queue ordering, presentation and resize synchronization. Validation,
internal and allocation errors from the presentation path are captured;
unavailable direct presentation falls back to the Vello readback path.
Vello remains optional and no new dependency or private API is used.

See [wgpu CompositionVisual](https://docs.rs/wgpu/30.0.2/wgpu/enum.SurfaceTargetUnsafe.html)
and [wgpu Surface](https://docs.rs/wgpu/30.0.2/wgpu/struct.Surface.html).

For the actual composition-swapchain fixture (hidden window, no user data):

```powershell
$env:WEASEL_RENDER_TEST_DIRECT_PRESENT = "1"
$env:WEASEL_RENDER_DUMP_DIR = "$PWD/build"
& build/windows/x64/release/test-render.exe --gtest_filter=LayoutRenderParity.MixedScriptsAndComments
Remove-Item Env:WEASEL_RENDER_TEST_DIRECT_PRESENT,Env:WEASEL_RENDER_DUMP_DIR
```

This exercises eight real candidate layouts, repeated frames, two resizes,
DX12 -> Vulkan -> D2D -> DX12 and owner destruction. In this strict test,
a failed DX12 composition presentation fails the test, not silently falls
back. The GPU conversion test compares each BGRA byte with the previous
CPU premultiplication algorithm on both DX12 and Vulkan. The direct window
test verifies successful presentation; offscreen fixtures verify the
pixels. Multi-monitor, visible compositor behavior, device removal and
Vulkan GPU-only presentation are still open.

Final presentation regression on the above Windows x64 system: eight
ordinary native-window cases and twelve styled vertical-writing cases
passed, with five DX12 presents per case (100 total), two resizes, and
backend switching. DX12 and Vulkan each passed 11 Rust tests, including
byte-exact GPU/CPU alpha conversion. All 46 default D2D native tests
passed, and all 56 D2D frame fingerprints matched the earlier baseline.
Vulkan produced all 56 ordinary frames; 55 matched the previous capture
byte-for-byte and one differed by at most one channel value in one pixel.
Workspace Clippy, Xmake lint, Cargo fmt, and the no-Vello platform build
also passed. No installed input method or user configuration was changed.

## Runtime diagnostics

The Experimental page shows the real server's last presented renderer, with an
independent read-only refresh once per second. Open a candidate window after
changing a preference. The diagnostic distinguishes Direct2D, Direct2D fallback,
Vello/DX12 direct composition, Vello/DX12 readback and Vello/Vulkan readback.
A pending or failed presentation never implies success. The CLI command
`weasel-config experimental status` reads the same status without taking the
configuration/deployment lock. A server without diagnostics, or one that has
exited, reports unavailable. Status transitions and errors are appended to
`renderer-<session>.log` in the existing log directory. The settings preview is
not a diagnostic publisher. The input IPC and user data are unchanged.
