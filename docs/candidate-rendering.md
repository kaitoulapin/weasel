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
    scene --> renderer["D2D / DWrite adapter"]
    frame --> window["WeaselPanel<br/>HWND · timers"]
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
preview tests remain in `TestThemePreview`.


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
(`candidate_layout` and `candidate_chrome`). All candidate arrangements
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

Each published frame is now an immutable Rust snapshot (`candidate_frame`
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
