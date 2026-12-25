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
    frame --> renderer["candidate_renderer<br/>D2D / DWrite"]
    frame --> window["WeaselPanel<br/>HWND · position · timers · hit testing"]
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
