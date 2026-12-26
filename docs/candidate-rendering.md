# Candidate rendering boundary

The Windows candidate window now runs inside the **existing** TSF host or
server process, on its original UI thread. The TSF COM interfaces and named
pipe protocol are unchanged. Settings preview also uses the same rendering
library.

```mermaid
flowchart TD
    source["Engine / TSF / Settings<br/>Context · Status · UIStyle"] --> facade["UI facade"]
    facade --> build["build_candidate_frame"]
    metrics["layout_metrics<br/>DWrite + shape measurement"] --> build
    build --> frame["Immutable candidate_frame<br/>Revision · content · style · geometry · DPI"]
    frame --> scene["Rust render scene<br/>Ordered shapes · text · icons"]
    scene --> renderer["Rust D2D / DWrite backend"]
    frame --> window["Rust PanelHost<br/>HWND · timers"]
    frame --> position["Rust position / interaction"]
    position --> window
    renderer --> presented["Last presented frame"]
    presented --> window
    window --> event["candidate_event<br/>Revision · action · index"]
    event --> adapter["Existing Engine / TSF callback adapter"]
    adapter --> source
```

* The layout algorithms accept an explicit measurement interface and monitor
  work area; they don't retain D2D, DirectWrite, HWND or engine objects.
* The frame owns its content and complete computed geometry. Paint and hit
  testing use the same frame and reversal transform, rather than querying
  the mutable layout solver. Direct2D owns its style rather than borrowing it
  from a window which may already have died.
* Events are validated against the current frame revision before dispatch.
  A newer, not yet presented frame must have the same page and hit geometry
  as the last successful paint before its pointer events may proceed.
  A click started on another candidate page cannot select a replacement
  candidate. Highlight-only revisions on the same page remain selectable.
* A native message retains the panel and its model through synchronous
  callback/reentrant destruction. GPU resource release is deferred until
  an active draw pass finishes.
* Layout is still computed synchronously and paint is delivered by the
  existing Windows message loop. This change does not introduce a new
  worker thread, process, IPC round trip or renderer implementation.

The value boundary and measurement interface let the Rust layout solver remain separate from native window positioning. Deterministic measurement fixtures and unchanged D2D pixel output guard the existing TSF integration.

`test-render` exercises all seven layout configurations, detached geometry,
fake measurements, reverse placement, stale candidate clicks and reentrant
window teardown on each supported architecture. The settings-specific
preview tests run through `weasel-config-ui-test`. A Rust-only local
renderer owns the same measured frame, DirectWrite formats, drawing and
DirectComposition surface; a Rust callback on PanelHost owns its presentation.
The CXX dispatch adapter is only compiled for legacy native consumers.


## Stable line boxes

The default row height in both horizontal and vertical candidate lists
(including fullscreen variants) is derived from the configured font sizes,
not the glyphs or the font selected by fallback. Each row reserves the
largest style ascent and descent and aligns all visible text roles to the
same first-line baseline, including rows without a comment. Wrapped text
can extend its row. For vertical candidate lists, horizontal ink overhang
is still reserved so italic or fallback glyphs are not horizontally clipped.

Explicit nonzero `linespacing` and `baseline` retain their existing alignment
and measurement behavior; true vertical writing (`vertical_text`) is
unchanged.

## Natural text and stable vertical columns

All text measurement and drawing preserve the original DirectWrite advances,
font size, fallback and ink extents. Horizontal lists do not reserve extra
character width. In vertical lists with automatic line boxes, the candidate
column has a minimum width measured from representative Han, kana, Hangul,
fullwidth and color-emoji glyphs in the actual selected font format. The
minimum is cached by format and width limit; a separate comment-column
minimum is used only if a comment is visible. The widest actual candidate
or comment may grow its column beyond that minimum, without padding each
character or shrinking emoji. Explicit line spacing, true vertical writing
and user max-width limits keep their existing behavior.

Native regressions cover natural candidate and comment metrics, stable
single-character page geometry, long words, mixed scripts, four DPI scales,
wrapping, fullscreen fitting, actual hidden candidate windows and ink
extents. Exceptional fallback sequences may still grow the window when
their actual extent exceeds the representative column floor.

The opt-in `StableCellWidthBenchmark.DISABLED_MixedCandidateMeasurement`
compares natural six-candidate measurement with and without a cached column
floor; it is not a timing gate in CI.


## Rust layout and renderer-neutral contract

The layout solver is now in the safe, platform-independent Rust core
(`candidate::layout` and `candidate::chrome`). All candidate arrangements
use the same typed, measured-value contract. The native adapter supplies
DirectWrite text extents, line boxes, cached column floors, and the existing
shape-containment query. The Rust solver handles natural widths, row/column
wrapping, right-to-left placement, preedit/auxiliary geometry, paging, icons,
mark geometry, rounding policy, shadow insets and fullscreen font fitting.
The native adapter still orchestrates font measurement and resizing, shape queries, fullscreen frame centering and the existing Win32 projection. The C++ solver classes now adapt these values to the existing
immutable frame; no parallel production geometry implementation is retained.

```mermaid
flowchart TD
    model["Engine / TSF / Settings"] --> adapter["Native frame adapter"]
    measurement["DirectWrite metrics and native shape queries"] --> adapter
    adapter -->|"CXX · measured values"| solver["Rust layout core"]
    solver -->|"CXX · geometry values"| adapter
    adapter --> frame["CandidateFrame · revision and geometry"]
    frame --> renderer["D2D / DWrite renderer (current)"]
    frame --> window["Native HWND host"]
    frame -.-> alternative["Optional renderer (future)"]
    window --> event["Revision-tagged candidate event"]
    event --> model
```

Following the model/backend separation in
[rime.toy](https://github.com/fxliang/rime.toy), this boundary deliberately
keeps window presentation separate from candidate geometry. It does not add
another process, change the TSF protocol, or require a particular renderer.
There is no Vello dependency yet. A future renderer can consume the same
immutable geometry and a font/glyph provider without owning the input model.

The deterministic native migration matrix freezes the original geometry at
`1b6592b`: 2,304 configurations spanning ordinary horizontal and vertical
lists, true vertical writing and column wrapping; four DPI scales, three
alignments, explicit and automatic baselines, empty/single/six/100-candidate
pages, mark and comment visibility, preedit, auxiliary and status icons.
The real DirectWrite geometry fixture covers all seven arrangements.
The offscreen GPU fixture renders mixed scripts, color emoji and comments in
both light and dark themes; its BGRA fingerprints can be compared between
builds without assuming identical fonts or drivers on different machines.


### Migration verification

Reference: `1b6592b` (original C++ layout), compiled in a detached worktree
using the same x64 Release MSVC toolchain as the Rust layout. On Windows,
Intel Core Ultra 5 125H (14 cores / 18 threads), Intel Arc graphics,
MSVC 14.44.35207, Rust 1.100.1, Xmake-managed LLVM 23.1.4:

* 2,304 deterministic fake-measurement configurations matched the original
  geometry fingerprints; all seven DirectWrite geometry fingerprints matched.
* All 14 offscreen BGRA fingerprints and dimensions matched, including color
  emoji, mixed scripts, two themes, and three fullscreen arrangements.
* The table reports the median microseconds per whole layout operation
  (including real DirectWrite measurement), from seven alternating pairs
  after one warm-up, with 100 operations per sample. There is no absolute
  performance gate because font rendering and machine load dominate this
  small computation.

| Layout | Original C++ (µs) | Rust layout (µs) |
| --- | ---: | ---: |
| Vertical list | 517.43 | 502.44 |
| Horizontal list | 250.97 | 252.04 |
| Vertical writing | 524.57 | 529.06 |
| Wrapped vertical writing | 558.49 | 595.19 |

The sample ranges overlapped; the wrapped case had a higher median, not a
verified statistically significant regression. These measurements are not
end-to-end keystroke latency. No TSF protocol, renderer or installed user
configuration was changed.


## Rust-owned candidate frames and interaction

Each published frame is now an immutable Rust snapshot (`candidate::frame`
in `weasel-core`) containing the original UTF-16 text and attributes,
status, the existing typed style snapshot, complete measured geometry,
revision, DPI, visibility, and both normal and reversed presentation
geometry. A CXX box is the native ownership boundary, with `Arc` references
shared by the interaction controller. Unchanged style values share the same
Rust owner across frame revisions.

The native `frame_projection` is retained as a read-only adapter for the
HWND host and legacy layout source. It is not an independent interaction
model. The painter now consumes the Rust frame directly through the scene
builder, with no independent C++ copy of drawing policy. No native handles
or callbacks are stored in the Rust model.

```mermaid
sequenceDiagram
    participant H as HWND / native source
    participant M as Rust CandidateFrame
    participant R as D2D renderer (current)
    participant I as Rust InteractionState
    participant E as Engine / TSF callback
    H->>M: freeze measured frame + revision
    H->>I: publish frame
    H->>R: draw Rust scene from current frame
    R-->>H: successful present
    H->>I: presented(frame, reversed)
    H->>I: pointer / wheel
    I-->>H: revision-tagged action
    H->>I: validate current revision
    H->>E: legacy synchronous callback
    Note over I,E: No Rust mutable borrow survives into the callback.
    E-->>H: may re-enter refresh or destroy window
```

The controller rejects input before first paint, after reversal or geometry
changes until presentation, on stale revisions, on candidate page replacement
during a press, and after reset/cancel. Highlight-only revisions on the same
page remain selectable; paging has priority over candidate hit rectangles.
Mouse movement, preview dragging, timers, clipboard capture and HWND lifetime
remain native platform concerns. No protocol change, new process, new crate
dependency or handwritten unsafe operation is involved.

On the same Windows x64 Release environment as the first-stage report, seven
alternating pairs (one warm-up pair excluded) compared full frame construction
against `d467947`. Fake metrics isolate the snapshot cost; the DirectWrite case
includes native font measurement. All figures are medians in microseconds.

| Layout | Metrics | Candidates | Before | Rust frame |
| --- | --- | ---: | ---: | ---: |
| Vertical | fake | 6 | 2.54 | 5.08 |
| Horizontal | fake | 6 | 2.57 | 4.66 |
| Vertical | fake | 100 | 15.52 | 42.04 |
| Horizontal | fake | 100 | 15.09 | 37.77 |
| Vertical | DirectWrite | 6 | 501.51 | 514.38 |
| Horizontal | DirectWrite | 6 | 274.33 | 264.14 |

The remaining microsecond-scale cost is principally the transition from
the native source model to the Rust-owned snapshot, plus precomputed hit
geometry. Real DirectWrite measurements have overlapping sample ranges and
do not establish a stable performance regression. The benchmark is opt-in,
not a timing gate. It measures construction, not end-to-end typing or paint.


## Backend-independent drawing and screen placement

The safe Rust core now generates ordered drawing commands directly from an
immutable CandidateFrame and transient visual state. It determines background,
shadow, highlight, text, labels, comments, paging, custom and animated marks,
status icon, writing direction, and reversed geometry. The Windows adapter
executes the complete list during the original BeginDraw / EndDraw / Present
scope. The rounded path generator also moved into Rust: both layout
containment and actual Direct2D rendering consume the original cubic curves.
The screen placement function uses actual window size and monitor work area,
with explicit device DPI, shadow offsets, sticky placement and reversal.

```mermaid
flowchart LR
    frame["Rust CandidateFrame"] --> scene["candidate_scene"]
    scene --> list["Ordered drawing commands"]
    frame --> position["candidate_position"]
    position --> host["HWND host · SetWindowPos"]
    list --> d2d["D2D execution adapter"]
    path["candidate_path · closed cubic curves"] --> d2d
    path --> metrics["Existing D2D shape containment"]
    list -.-> vello["Optional Vello backend (future)"]
    path -.-> vello
```

The remaining graphics operations are platform-specific: COM lifetime,
D3D/DXGI/DComp device and swap-chain acquisition/recovery, DirectWrite font
fallback, shaping and glyph metrics, D2D brush/blur/bitmap execution, Win32
icon resources and presentation. The Windows printf-style label formatter is
deliberately retained during this migration; no label format semantics change.
The next step can migrate the actual Windows device/text adapter without
rewriting the scene; an alternative backend can share the path and scene
contract without implementing candidate drawing policy again. No Vello
dependency, new thread, IPC protocol change or handwritten unsafe Rust has
been introduced.

The pre-migration reference is `878ccf6`. The extended real GPU test covers
seven layout configurations × two themes × four variants (56 frames):
mixed scripts/emoji, auxiliary text, shadows and borders, hover highlight,
custom label formatting, transparent text roles, reversal and animated marks.
The x64 reference and both migrated x64/x86 builds have identical dimensions
and BGRA pixel fingerprints; the complete 2,304-case deterministic layout matrix
and existing native tests are also retained. Pure Rust tests cover
drawing order, UTF-16, icon precedence, hidden frames, reversal and panel
placement including oversized/negative-coordinate monitors and device DPI.


Validation: Windows 11, MSVC 14.44.35207, Rust 1.100.1, Xmake-managed LLVM
23.1.4 (same Intel Ultra 5 125H / Arc GPU as earlier comparisons).
Rust core: 35 tests and strict Clippy; x64 and x86: 41 native tests each.
x64 Server, TSF, Settings UI, ThemePreview and SystemTheme build and test
entry points verified; x86 TSF also built. ARM64 and end-to-end keystroke
latency were not measured in this batch.


## Windows graphics resource owners

The default backend still uses the same WARP-first Direct3D 11, DXGI,
Direct2D, DirectComposition and DirectWrite stack. The SDK calls now live
in `weasel-platform/src/graphics`, rather than owning the resources in
the C++ candidate panel. The platform module includes:

- `SharedGraphics`: typed COM owners for the device and factories, built
  transactionally; a failure drops partial resources. The single-threaded
  D2D factory is cached per UI thread/apartment rather than globally shared
  between unrelated TSF threads.
- `WindowGraphics`: device context, premultiplied swap chain, visual and
  target, back buffer, brush and WIC icon cache; detaches the old bitmap
  before resizing and drops temporary effects and icon bitmaps via RAII.
- `TextGraphics`: DirectWrite factory lease, bounded font-format LRU,
  fallback mappings, line spacing, layout creation and measured extents.
  UTF-16 is preserved, including natural glyph width and vertical overhang.
- Draw execution: clear, BeginDraw/EndDraw, Present, rounded shape paths,
  fill, Gaussian blur, stroke, color-glyph text and icon bitmaps.

```mermaid
flowchart TD
    core["weasel-core · Rust frame / scene / geometry"] --> adapter["Existing native panel / paint dispatch"]
    adapter --> text["weasel-platform · TextGraphics"]
    adapter --> owner["weasel-platform · WindowGraphics"]
    shared["SharedGraphics · per UI apartment"] --> owner
    shared --> text
    text --> dwrite["DWrite text format / layout"]
    owner --> gpu["D3D11 · DXGI · D2D · DComp"]
    owner --> wic["WIC · owned temporary GDI bitmaps"]
    owner --> device["Present on the existing HWND"]
```

The CXX boundary retains explicit, synchronous COM projections for the
existing host and native test fixtures. Borrowed interfaces are retained
by their Rust owner while the C++ ComPtr takes an independent reference.
Text-layout and geometry return values transfer exactly one COM reference
to ComPtr::Attach. On resize the native back-buffer projections are dropped
before Rust releases its own buffer; this is required by ResizeBuffers.
The legacy loader-lock guards and deferred owner list remain in the host:
COM/GPU resources must not be released by TLS or CRT destructors under
the loader lock. No render thread or process is added.

The native adapter still parses the existing font descriptor and printf
label syntax, obtains live HWND DPI, supplies icon resource handles and
dispatches the drawing list. The native host owns the message loop and
device-recovery scheduling. These are transition adapters, not separate
drawing implementations. The next milestone is consolidating the native
host and scene dispatch behind the Rust backend boundary. The portable
core has no Windows dependency; the single native static archive includes
core and platform exports, while Server and Settings reuse their normal
Cargo dependency graph. No new dependency versions are introduced.

The migration retained the 56-frame real GPU comparison against the
original C++ painter and introduced actual window resource regression
tests: zero-size resize, real ResizeBuffers, status icon decode/cache,
detach/reset/re-attach and distinct factories in separate apartments.
The tests do not install an IME or edit the real user's configuration.


Validation on the same Windows 11 / MSVC 14.44.35207 / Rust 1.100.1 machine:
all 56 reference frame dimensions and BGRA fingerprints match on x64 and
x86. Each architecture passed 43 native render tests, including the two
new resource-lifecycle regressions. Core (35 tests) and platform graphics
(11 tests) passed, as did strict Clippy and managed LLVM 23.1.4 formatting.
Server, Settings UI and both TSF architectures link successfully; native
ThemePreview, SystemTheme, RustStyle and ConfigMenu tests pass. No ARM64
execution or end-to-end performance claim is made for this batch.


## Rust window host and scene execution

```mermaid
flowchart TD
    client["Server / TSF / Settings"] --> adapter["C++ facade and compatibility projection"]
    adapter --> metrics["Native measurement orchestration"]
    metrics --> frame["Rust candidate frame / layout / interaction"]
    frame --> scene["RenderScene · ordered immutable commands"]
    adapter --> host["Rust PanelHost · HWND and message lifetime"]
    scene --> backend["Rust WindowGraphics · one scene call"]
    host --> backend
    backend --> d2d["D2D / DWrite / DComp / WIC"]
    host --> events["Typed window events"]
    events --> adapter
    scene -. "future optional backend" .-> vello["Vello experiment (not implemented)"]
```

`PanelHost` owns the HWND, module-scoped class lease, timer and refresh
state, preview drag and coordinate operations. The window owns a strong
state reference from successful `WM_NCCREATE` to `WM_NCDESTROY`; dispatch
retains a separate reference across synchronous callbacks. The CXX callback
adapter references the C++ facade weakly, avoiding strong ownership cycles.
The existing graphics deferral and loader-lock protections remain in place.
No second thread, process or protocol has been introduced.

The renderer now receives the complete Rust scene in a single call. Rust
executes ordered drawing, resolves and owns custom status icons, and scopes
BeginDraw/EndDraw. Font descriptor parsing and the bounded single-wide-string
label formatter are Rust code, including the legacy valid format behavior;
invalid variadic formats produce no label rather than accessing missing
arguments. The Win32 clip-capture path scopes the DCs, selected bitmap and
clipboard ownership instead of relying on manual paired cleanup.

The C++ facade still exposes the existing public TSF/UI model, orchestrates
legacy measurement and device recovery, keeps COM format projections alive,
and translates candidate events to the original callbacks. This is not an
independent native painter. The platform-neutral scene is the architectural
boundary for an alternative backend; the Vello experiment must still solve
text shaping/glyph presentation and Windows surface integration explicitly.

The native host integration tests are linked through Xmake (including the
actual CXX callback), while Cargo graphics unit tests remain independent of
the native C++ library. No real user clipboard contents or installed IME are
changed by the tests.

Validation for this batch, on Windows 11, MSVC 14.44.35207, Rust 1.100.1
and Xmake-managed LLVM 23.1.4: core 37 tests, graphics/platform 13 tests;
strict Clippy and formatting pass. x64 and x86 each pass 45 native render
tests and match all 56 existing reference dimensions and BGRA fingerprints.
The added native tests verify timer cancellation after HWND recreation and
compare supported label formats directly with MSVC's wide formatter.
Server, Settings UI and x64/x86 TSF are built; ThemePreview, SystemTheme,
RustStyle and ConfigMenu native tests pass. ARM64 and actual third-party TSF
host injection/unload remain CI or manual validation work.


## Dedicated safe render crate

```mermaid
flowchart TD
    native["C++ TSF / Server / Settings compatibility facade"] --> entry["Xmake-generated CXX adapter"]
    entry --> platform["weasel-platform: DWrite metrics, HWND, D2D and recovery"]
    platform --> render["weasel-render: measurement orchestration, panel state, fullscreen fit"]
    render --> core["weasel-core: value models, geometry, immutable frame and scene"]
    render -->|safe LayoutMetrics trait| measure["DirectWrite measurement implementation"]
    measure --> platform
    core --> scene["RenderScene"]
    scene --> platform
    scene -.-> future["Optional alternative renderer, e.g. Vello (future)"]
```

`weasel-render` is a normal workspace member with `forbid(unsafe_code)` and
only one local dependency (`weasel-core`). Its `LayoutMetrics` interface is
strongly typed and has no Windows dependencies, foreign pointers or COM
objects. The old six C++ layout classes and twelve source/header files are
retired. Layout now directly produces owned `FrameLayout` values, including
normal/wrapped/vertical writing modes, measured text segments, chrome,
rounding, and bounded fullscreen font fitting. Before deletion all 2,304
frozen matrix cases were also compared field-by-field between the old and
new layouts. The permanent regression tests now call the production path
against the frozen geometry digests, not the retired solver.

The real DirectWrite backend implements the safe measurement trait inside
`weasel-platform`. Unlike the generic CXX test adapter, production makes no
per-string round trips to C++. It owns the active font COM references in
addition to the LRU cache and retains column-width sampling caches. Shape
containment and device-recovery decisions also live in Rust; the remaining
C++ compatibility facade releases its independent COM projections at the
right time and preserves the existing loader-lock deferral. No crate cycle,
new registry dependency, IPC protocol, or render thread is introduced.

Window motion, sticky/reversed positioning state, revision generation, size
cache, cursor de-duplication, pressed indicator animation, and capture
rectangle policy are in the safe render crate. The Rust HWND owner still
performs actual Win32 operations. The CXX projection transfers the frame
once and reuses unchanged style ownership; candidate events remain the
existing synchronous native callbacks. The new crate's unit tests run as
part of `weasel-config-test` on each Windows CI architecture.

The C++ `UI`, `WeaselPanel`, `D2D`, and metrics facades are still required by
the existing TSF and native clients. They coordinate synchronous foreign
callbacks, COM projections and loader-lock-safe deferral; they no longer
implement the layout algorithm or per-primitive render loop. The alternate
backend can consume the same value model and safe measurement interface.

Validation for the render-crate migration (Windows 11, MSVC 14.44.35207,
Rust 1.100.1, Xmake-managed LLVM 23.1.4): 37 Core, 6 Render, and 15
Platform unit tests pass; strict Clippy and formatting pass. x64 and x86
each pass 46 native tests, including factory recovery without font
reinitialization. All 56 rendered pixel fingerprints and 7 DirectWrite
geometry fingerprints match the previous baseline on both architectures;
the 2,304 deterministic geometry cases also match. Server, Settings UI,
and both TSF variants build, and ThemePreview, SystemTheme, RustStyle and
ConfigMenu native tests pass. The isolated DirectWrite factory test
verifies active owned formats survive factory replacement independently
of the system's shared factory identity. ARM64 and third-party TSF
injection/unload have not been executed locally.

## Independent renderer latency under CPU contention

The strict CPU-first Direct2D/WARP path uses the shared BGRA transport. The
managed independent process starts at Above Normal by default. The Experimental
page and CLI can explicitly select Normal, Above Normal or High; Realtime is
not available. The independent renderer restarts automatically after a priority or backend change, without restarting the input service. The actual Windows
class is queried from the live renderer for diagnostics. The TSF host process
(including its foreground thread) and Server are not reprioritized. The
transport declares its long-running thread-pool callback, the renderer uses
the supplied authoritative host layout without repeating DirectWrite layout,
and a still-hidden composing HWND no longer presents an unnecessary transparent
first frame while awaiting pixels. The latest-revision and no-fallback
contracts are unchanged.

On the Windows x64 development machine, an isolated, prewarmed WARP renderer
and its test host were restricted to the same two logical CPUs, with four
competing normal-priority workers. Each run sampled six reopen frames and
24 warm frames. Times are milliseconds, from submission of the already-built
candidate frame to successful local presentation (not physical screen scanout).
These are controlled contention samples, not a guarantee for every workload.

| Configuration | Reopen median | Warm median | Warm P95 |
| --- | ---: | ---: | ---: |
| Before, idle Normal | 3.52 | 1.93 | 3.87 |
| Before, loaded Normal (A/B) | 246.80 / 188.63 | 67.14 / 130.66 | 256.21 / 239.59 |
| Before, loaded Above Normal (priority only) | 17.50 | 2.65 | 102.92 |
| After, idle Normal | 2.73 | 1.81 | 2.44 |
| After, loaded Normal (A/B) | 234.71 / 12.34 | 66.88 / 5.61 | 162.03 / 88.39 |
| After, loaded Above Normal | 6.24 | 2.57 | 2.80 |

The revised loaded Above Normal reopen P95 was 10.17 ms. The local WARP
reference under the same artificial load measured layout plus rendering
(so it is not directly comparable to the remote submission interval):
33.37 ms median, 74.74 ms P95. Six horizontal/vertical/vertical-writing
image pairs at 96/192 DPI matched byte-for-byte between renderer-side
measurement and the owner-supplied geometry.

The ignored `actual_warp_affinity_contention` platform test runs against
a staged renderer via `WEASEL_RENDERER_TEST_EXE` and confines the artificial
load to two CPUs. The regular `owner_geometry_preserves_actual_warp_pixels`
test verifies geometry and premultiplied pixels without desktop capture.

The isolated `actual_renderer_priority_preferences` regression launches a real renderer for each supported class, rejects Realtime to the default, verifies the host class stays unchanged, compares Windows with reported diagnostics, and checks that terminated renderers leave no live priority status.

## Independent redraw after window placement

The legacy position solver reused the last candidate HWND Y coordinate in the
bottom field of its input rectangle. This is not necessarily an ordered caret
rectangle, particularly for above-caret placement or a large shadow offset.
The independent transport incorrectly serialized this synthetic rectangle as the
physical caret anchor. A subsequent hover-only redraw then failed snapshot
validation; strict mode cleared an otherwise valid candidate image.

PanelState now stores the caret anchor separately from the projected placement
Y. Legacy positioning input and behavior remain unchanged, but the remote
snapshot and monitor lookup receive the physical anchor. The transport still
rejects genuinely malformed rectangles, and snapshot/geometry rejections emit
diagnostics without candidate text.

The isolated real-process regression
`positioned_caret_remains_valid_for_independent_hover` reproduced Failed before
the fix and retained the same stream and presented image on repeated hover
redraw after the fix. It covers both hardware Direct2D persistent composition
and WARP shared-BGRA transport. The safe panel test additionally covers
above-caret and shadow-offset placement, negative monitor coordinates, cursor
following and HWND reset.
