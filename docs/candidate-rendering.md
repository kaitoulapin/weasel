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

The value boundary and measurement interface allow layouts and window
positioning to be ported separately to Rust, with deterministic fake
measurement tests and unchanged D2D pixel output as reference. Preserve
the existing TSF integration rather than requiring a new frontend protocol.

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
