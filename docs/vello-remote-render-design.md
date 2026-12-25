# Remote candidate rendering experiment

Status: design assessment, not implemented. Branch: exp/ui/vello-remote-render.
The in-process TSF Vello experiment remains separate and stashed.

## Existing behavior

Weasel's TIP owns the ordinary candidate window through CCandidateList and
WeaselPanel. The server-side UI mainly presents notifications. The TIP must
continue to honor ITfUIElementMgr::BeginUIElement, document/context lifetime,
caret position, focus, and host-provided integrated candidate UI.

The current CandidateFrame already groups content, style, DPI, geometry and
revision. WeaselPanel::Refresh builds the frame using d2d_layout_metrics;
D2D::DrawFrame converts it to a RenderScene and passes temporary native COM
format addresses to the renderer. Those addresses cannot cross a process
boundary; moving only the draw call is not a valid process split.

## Reference implementations

- [rime.toy UI IPC v1](https://github.com/fxliang/rime.toy/blob/0e00eaa2c028db03faa319781f79afc62ab6df2d/docs/ipc-ui-v1.md)
  and [schema](https://github.com/fxliang/rime.toy/blob/0e00eaa2c028db03faa319781f79afc62ab6df2d/proto/ui.proto):
  a dedicated host/UI connection transfers candidate-state snapshots,
  revisions, placement and interaction intent, not raster images. It uses
  bounded latest-value UI state, a connection epoch, and non-blocking
  application-side I/O.
- [determ1ne/weasel-rs renderer schema](https://github.com/determ1ne/weasel-rs/blob/96e69089f41c2582ac3f8dc16128331953c30857/common/proto/renderer.proto)
  and [TIP schema](https://github.com/determ1ne/weasel-rs/blob/96e69089f41c2582ac3f8dc16128331953c30857/common/proto/tip.proto):
  renderer snapshots and interaction events are separated from TIP input,
  with context tokens, revisions, physical anchor coordinates and
  explicit visibility.
- [ksqsf/weasel-rs IPC state machine](https://github.com/ksqsf/weasel-rs/blob/36480060f51fe89f0fbab3d3175b57091347d682/ipc-core/src/message.rs):
  monotonically increasing input sequence numbers, bounded outstanding work,
  cancel/applied progress and candidate revisions. Borrow these invariants,
  not its complete input protocol.

All three examples isolate the UI/renderer; none is a ready-made pixel
transport for a TIP-owned window.

## Proposed boundary

```mermaid
flowchart LR
  subgraph T["Injected TSF process"]
    TIP["TSF COM / composition / input"]
    HWND["Candidate HWND, placement, visibility"]
    PRESENT["Thin DirectComposition presenter"]
    HIT["Hit map for displayed revision"]
    TIP --> HWND
    HWND --> PRESENT
    HIT --> TIP
  end
  subgraph S["Server / isolated renderer worker"]
    ENGINE["Engine / existing IPC"]
    MODEL["Versioned render snapshot"]
    LAYOUT["DirectWrite / layout metrics"]
    FRAME["Immutable candidate frame / scene"]
    GPU["Vello or D2D offscreen renderer"]
    ENGINE --> MODEL --> LAYOUT --> FRAME --> GPU
  end
  TIP <-->|Existing input and commit IPC| ENGINE
  HWND -->|"Render side channel: DPI, physical anchor, visibility, revision"| MODEL
  GPU -->|"Shared composition surface or BGRA slots"| PRESENT
  FRAME -->|"FrameReady: size, revision, hit geometry"| HIT
  HIT -->|"Hover / redraw intent; existing input callbacks for actions"| MODEL
```

Preserve the existing synchronous input interface and TIP integration. Render
I/O is a distinct asynchronous, bounded channel. No wait for a GPU fence,
swap-chain present, worker restart, or pixel copy on the normal key IPC path.

The remote renderer owns text shaping, fonts, icons, style, DPI-dependent
measurement, scene construction and rasterization. TIP maintains its own
candidate HWND, focus, visibility rules, screen positioning, TSF-managed
composition and mouse hit-testing using metadata from the *displayed* frame.
A failure or unmatched frame falls back to the current local D2D path.

The compact request is a logical snapshot rather than interconnected CXX
objects:

- session ID, connection epoch, context/window generation, input/content
  revision, requested frame revision;
- content, status, resolved style (or style generation), physical screen
  anchor/work area, DPI; layout flags and hover/animation intent;
- window visibility and surface generation.

FrameReady identifies the same session/epoch/generation/revision and contains
pixel extent, format, presentation resource/slot, geometry needed for
positioning and hit testing, and renderer/presentation status. Hide and
generation invalidation win over outstanding frames. Old responses and
events are rejected, not applied to a replacement context.

## Presentation options

### DX12: first-choice cross-process DirectComposition surface

The pinned wgpu 30.0.2 implementation exposes
[SurfaceTargetUnsafe::SurfaceHandle](https://docs.rs/wgpu/30.0.2/src/wgpu/api/surface.rs.html).
Its DX12 backend uses IDXGIFactoryMedia::CreateSwapChainForCompositionSurfaceHandle.
Windows explicitly permits a producing process to create a swap chain and a
different process to associate it with a composition visual via
[CreateSurfaceFromHandle / SetContent](https://learn.microsoft.com/en-us/windows/win32/api/dcomp/nf-dcomp-idcompositionvisual-setcontent).
The handle is created by
[DCompositionCreateSurfaceHandle](https://learn.microsoft.com/en-us/windows/win32/api/dcomp/nf-dcomp-dcompositioncreatesurfacehandle).

Prototype two processes: the presenter owns a hidden candidate-like HWND and
its DirectComposition visual; the renderer owns its DX12 device, Vello scene
and swap chain, with an appropriately duplicated surface handle. Pass only
the handle valid in the recipient process, never an address or the source
process's raw handle. Keep both handles and the surface alive until ownership
is explicitly released. Authenticate bootstrap and bound resource lifetimes.

The existing GpuPresenter already selects premultiplied alpha and supports
public wgpu surfaces. This approach requires validating premultiplied BGRA,
resize, cross-process composition, and DWM visibility before adoption; the
documented API path is not yet an actual verified cross-process result.

Use two reusable presentation slots (or another explicitly synchronized
publication mechanism) so the TIP selects the pixels and corresponding hit
geometry together. Do not overwrite a slot still displayed or in use, and do
not equate GPU submission with visibility. Release on hide, reconfiguration,
disconnect or acknowledgement with bounded lifetimes.

### Vulkan and portability: CPU shared-memory baseline

The Vulkan path currently renders offscreen and reads back premultiplied BGRA
in the renderer. Share bounded immutable/double-buffered pixel slots using
file mapping and publish metadata over the render channel. TIP uploads and
composites pixels; it does not initialize wgpu or Vello. For an 840 x 70
candidate surface a BGRA frame is about 230 KiB; even 60 such frames per second
is about 13.5 MiB/s, but readback, synchronization and upload latency still
need measurement. Avoid sending image payloads on the key-response pipe.

DX12 cross-device resource sharing and Vulkan external-memory interop are
possible later, but the latter is not provided by the same public wgpu
SurfaceHandle path. Do not introduce raw GPU interop or cross-API sharing
until the simple paths are measured.

## Experiment sequence

1. Isolated two-process DX12 SurfaceHandle proof: render transparent patterns
   into a surface in one process, present in the other, verify pixels,
   resizing, lifetime and forced worker exit. No TSF installation.
2. Prototype versioned render requests and FrameReady messages with a fake
   presenter, cancellation, latest-frame-wins, session isolation and bounded
   waits. Validate cross-bitness; never transmit COM pointers.
3. Move the existing candidate frame and text measurement into the renderer
   worker and compare outputs with current D2D and Vello fixtures. Test both
   normal horizontal/vertical and true vertical writing, DPI changes,
   variable fonts, emoji, shadows and transparency.
4. Add the optional TSF presentation adapter using the existing local HWND
   and callbacks. Validate integrated UI suppression, cross-window focus,
   dual sessions, mouse/scroll, stale clicks, window movement, monitor/DPI
   transitions, deployment/sync and recovery from a stalled renderer.
5. Measure first-frame and steady-state latency, memory, CPU/GPU copies,
   fallback and input-thread responsiveness. Keep the feature disabled by
   default until real applications pass; no changes to installed input method
   or user configuration are needed for the first proof.
