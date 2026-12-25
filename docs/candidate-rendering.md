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
