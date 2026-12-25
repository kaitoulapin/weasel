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

## Stable East Asian candidate cells

Candidate and comment blocks in vertical candidate lists (including fullscreen)
reserve at least `ceil(1.45 * em)` per wide/fullwidth Unicode grapheme or emoji.
The allowance is derived from the configured font size and DPI: regular Han
advances are close to 1em, but common Windows emoji fallback reaches about
1.4em. This keeps the vertical list width stable when equally long candidates
are replaced. Horizontal lists, including fullscreen, use natural DirectWrite
advances for all scripts and emoji, retaining the original font sizes and
configured candidate spacing.
The actual glyph positions and font shaping are not changed; the extra space
is reserved in the candidate block, not inserted into the candidate text.

Use the Windows-provided ICU (available since Windows 10 1903, already the
minimum supported version) for East Asian Width, emoji properties and grapheme
segmentation. DirectWrite supplies real advances, including ligatures and
fallback, so unusual glyphs wider than a nominal cell retain their extent.
The single-scalar and ASCII paths avoid allocating a break iterator. Latin,
halfwidth kana, other proportional scripts, preedit, labels and marks preserve
natural sizes. Wrapped text and candidates for which reservation would exceed
`max_width` retain existing natural layout. Explicit line spacing and true
vertical writing retain the legacy width behavior. Actual ink overflow can
extend the box; missing-font sequences that shape as multiple wide glyphs
are not clipped to one cell.

The native rendering test covers mixed Chinese, Latin and color-emoji
fallback, changing comments and highlighted candidates, fullscreen font
fitting, wrapped candidates, ink extents and a hidden real candidate
window. The cell-width regressions also cover Japanese kana, Hangul,
fullwidth/halfwidth forms, decomposed accents, emoji joiner sequences,
flags, skin tones, keycaps, mixed scripts, italic text, four DPI scales,
both fullscreen variants, explicit constraints and actual window geometry.

The opt-in `StableCellWidthBenchmark.DISABLED_MixedCandidateMeasurement`
case compares measured six-candidate batches with and without cell reservation
using the same DirectWrite formats; it is not a timing gate in CI.
