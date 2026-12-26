# Remote candidate rendering experiment

Status: standalone renderer executable, real candidate rendering and both transport paths verified; production TSF broker/owner integration and installer activation remain disabled. Branch: exp/ui/vello-remote-render.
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
documented API path has now been verified in the two-process test below.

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

## Native proof of concept

The opt-in Windows test `graphics::remote::tests::dx12_cross_process_surface_actual_pixels_resize_and_restart` in `weasel-platform` runs separate consumer and producer processes. The consumer owns only the test HWND and DirectComposition device/visual (no Direct3D rendering device). It creates the composition surface, duplicates its kernel handle directly into the spawned producer, and attaches the surface to the visual. The child opens that handle via wgpu's public DX12 SurfaceHandle target and uses the existing Vello GPU premultiplication/presentation path. The temporary-directory handshake transfers a handle and test signals, not frame pixels. This test is intentionally not a production IPC design.

The test uses a white reference window and a non-activating transparent host window. Its desktop pixel sampling is for verification only; there is no CPU readback or pixel copy in the presenter or rendering path. It uses per-monitor-v2 physical coordinates, so the test does not confuse DPI virtualization with incorrect presentation.

### Measured on the development laptop (2026-12-25)

- Windows build 26300.10253, x64, Intel(R) Arc(TM) Graphics, DX12.
- Rust 1.100.1, MSVC 2022 14.44.35207, xmake 3.1.3+HEAD.e844abc40, wgpu 30.0.2, Vello 0.12.1.
- Both rendering-process generations produced the expected pixels at 128×64, 192×96 and 96×48, including transparent margins and 50% alpha over white.
- Opaque red/blue: COLORREF 0000ff / ff0000; semi-transparent green: 7fff7f; transparent: ffffff. All sampled values were exactly equal to the expected colors (test tolerance permits small driver color differences).
- A forced renderer exit was followed by visual detachment, verified clearing, fresh handle transfer, and successful presentation with a new renderer process. Normal exit and cleanup were verified as well.
- Six frames, two original child process lifetimes; final run 6.84 seconds including process/GPU initialization, not a frame latency benchmark.
- 40 config UI + 42 core + 28 platform ordinary tests passed. Full workspace Clippy passed with warnings denied. Existing interactive D2D, DX12 composition, Vulkan readback and fallback regression passed (4.56 seconds).

Run the ordinary tests via:

```powershell
xmake f -p windows -a x64 -m release --toolchain=msvc --tests=y --vello=y -y
xmake build weasel-config-ui-test
```

Run the ignored desktop test separately from the x64 platform test executable:

```powershell
$exe = (Get-ChildItem build/.objs/weasel-config-ui/windows/x64/release/config-ui-cargo/x86_64-pc-windows-msvc/release/build/weasel-platform -Filter 'weasel_platform-*.exe' -Recurse | Sort-Object LastWriteTime -Descending | Select-Object -First 1).FullName
& $exe --exact graphics::remote::tests::dx12_cross_process_surface_actual_pixels_resize_and_restart --ignored --nocapture
```

The test briefly creates a non-activating visible test window; run on an unlocked interactive desktop. The proof is restricted to two same-user native x64 processes and DX12. It does not yet establish mixed-bitness or integrity-level behavior, production revision/frame synchronization, candidate layout parity, Vulkan transport, or input-to-display latency. Integration must preserve the existing TSF lifecycle and input path and should use a bounded asynchronous side channel.
## Versioned render IPC prototype

The canonical schema is `weasel-rs/weasel-ipc/proto/render.proto` (proto3,
package `rabbit.render.v1`). Prost 0.14.6 generates the Rust types in Cargo's
output directory with prost-build and Protox 0.10.0. Protox is a build-only,
pure-Rust protobuf compiler; no system protoc or checked-in generated code is
required. Tokio 1.55.0 provides async byte-stream framing. The new
`render-protocol` and `render-transport` features are opt-in; the existing
input protocol and feature set remain unchanged.

Each packet has a little-endian 32-bit body length (1 MiB maximum) followed
by a protobuf envelope carrying protocol version 1. Candidate text and
resolved style string fields preserve raw UTF-16LE units. HWNDs, pointers
and COM interfaces are never sent as data. Slot offers carry only the
kernel handle already duplicated into the recipient process, encoded as
fixed64, and bounded shared memory capacity where required. The production
resource importer will additionally validate whether handles fit the
recipient architecture, the authenticated peer, and the actual mapping.
Frame extents, stride, hit rectangles and mapping capacity are checked.

The state machines do not depend on Tokio or a graphics backend:

- A stream is identified by session, connection epoch, context, window and
  surface generation. Frame and input revisions must not regress.
- Each renderer pool retains one newest pending snapshot and exactly two
  slots. Work on an old unpublished frame can be discarded locally once
  the rendering resources are safe. Published slots cannot be silently reused.
- FrameApplied confirms the new visual selection, not the release of the
  previous slot. FrameRelease distinguishes never-attached Discarded and
  independently confirmed Retired. The native adapter still needs to
  establish a compositor-safe retirement signal; the protocol does not
  equate submission, commit or elapsed time with visibility.
- Hide clears queued work and retires the currently attached slot. Old
  FrameReady messages cannot resurrect a hidden window. Pointer actions
  require an exact currently requested and applied frame.
- A Tokio read/write timeout or cancelled partial message poisons that
  connection half; the caller must close the connection rather than
  resume/replay it. Named-pipe I/O and rendering are distinct tasks, and
  TSF must never block on either.

```mermaid
stateDiagram-v2
    [*] --> Free
    Free --> Rendering: take latest snapshot
    Rendering --> Free: stale/failed, drained
    Rendering --> Ready: completed and published
    Ready --> Free: exact discard
    Ready --> Displayed: FrameApplied
    Displayed --> Retiring: new visual or Hide
    Retiring --> Free: exact FrameRelease after compositor retirement
```

The tests use a synthetic renderer in a separate real process over Tokio
Windows named pipes, not the actual candidate layout or GPU resources. They
exercise coalescing, acknowledgement ordering, stale revisions, hidden
frames, bounded malformed inputs, UTF-16, timeout and cancellation; the
same binary fixture can pair x64 and x86 peers. Production pipe bootstrap,
authentication, handle duplication, runtime/thread ownership and real
surface retirement remain to be integrated in the next stage.

### Vulkan compatibility note

The pinned wgpu 30.0.2 has no VulkanSwapchainKind. wgpu 31.0.1 adds transparent
Vulkan-DXGI HWND presentation, but external CompositionVisual and SurfaceHandle
targets still dispatch exclusively to DX12. The Vello 0.12.1 release and
main branch currently require wgpu 30. Keep the cross-process DX12 surface
and Vulkan shared-memory paths under the same protocol without custom HAL
interop until upstream exposes a suitable Vulkan surface target.
Protocol test result (2026-12-25, same Windows x64 development system):
- x64 and x86: 16 tests per architecture with the optional render transport
  (plus the invoked child fixture in each run).
- Mixed-bitness real process pairing passed in both directions, x64 → x86 and
  x86 → x64; fixed-width wire values and latest-frame/retirement ordering
  verified. No actual kernel handles or GPU pixels were transported in this fixture.
- x64 all IPC features: 25 passed, including existing named-pipe client,
  server, timeout and cancellation regressions.
- Default/no-feature IPC: 6 passed, with an empty dependency tree.
- Strict Clippy all IPC features/all targets passed; ARM64 render transport
  cargo check passed (not runtime tested).
## Real independent rendering worker

The optional `weasel-platform/independent-renderer` feature implements the
producer behind the same schema and slot state machine. `SnapshotInput` and
`encode_snapshot` project owned Core candidate, status and style values into
the protobuf schema, preserving raw UTF-16. The producer reconstructs those
values, uses the same DirectWrite format cache, layout solver, candidate
frame/position/scene construction and Vello glyph capture as the existing
renderer. Measurement owns its DirectWrite and D2D shape factory on a
dedicated rendering STA; it does not own a candidate HWND or D3D11 swapchain.

`serve` owns the Tokio control channel and uses bounded queues to a separate
GPU thread. It retains at most one pending latest snapshot, starts jobs only
with a free lease, publishes only the matching completed frame, and closes the
generation on rendering/transport failure. DX12 presents into an authenticated
composition handle, with bounded public wgpu GPU completion on the renderer
thread, never CPU readback. Vulkan writes premultiplied BGRA into the verified
mapping extent of the exclusive slot. Both resource types are RAII-owned.
Native bootstrap must authenticate the peer, validate handle transfer and
guarantee its advertised type before calling this entry point; do not turn
arbitrary numeric handles from an untrusted pipe into Rust native handles.

The real, interactive `actual_independent_candidate_worker` test starts
a distinct renderer process, duplicates the actual kernel surface or mapping
handles into that child, then uses Tokio named pipes for protobuf snapshots,
FrameReady and acknowledgement. The child's actual graphics resources are
initialized on a dedicated GPU thread. The presenter test process owns the
HWND and composition visual. For DX12 it attaches the returned surface and
checks composed highlight and dark text pixels on the desktop; for Vulkan
it checks the received mapped BGRA pixels, including premultiplied channels,
opaque highlight and text, and intermediate alpha. These are test-only pixel
observations, not a new CPU copy in the normal DX12 path.

Measured x64 on Intel Arc:
- Horizontal candidates with Chinese, emoji and comments at 96 DPI:
  both backends 270×72, three hit rectangles.
- Vertical candidates at 144 DPI: both backends 180×204, three hit rectangles.
- DX12 real displayed glyph/highlight pixels passed; Vulkan shared BGRA alpha
  and glyph/highlight color checks passed; both worker processes closed normally.
- The test uses two frames per surface generation without reusing displayed
  slots. Production compositor retirement proof is deliberately not assumed.
- The final two-process candidate test took 6.36 seconds including worker/GPU startup.
- Core → protobuf → Core style and raw UTF-16 round trip tested; malformed
  geometry/text sizes rejected before the native layout solver.

The prerequisite is **Independent rendering mode** (`独立渲染模式`),
`experimental/independent_rendering: false` by default. The Rabbit-only
configuration API, CLI option, and five localized UI toggle with disabled
renderer/GPU dropdowns when off are defined behind
`independent-rendering-settings`. Do not enable that settings feature in a
distribution until the actual TIP presenter and trusted renderer bootstrap
are included. At this earlier prototype stage the production TIP still used its native
local path. The worker was not yet bundled; the following sections describe
the subsequent standalone and installable integration.

Remaining integration: trusted per-session renderer launch/handle broker,
user-facing worker binaries and icons, native TIP HWND/visual attachment,
nonblocking delivery to the owner thread, compositor-confirmed slot
retirement, local D2D failure recovery and actual TSF lifecycle tests.
Regression validation: 22 independent-platform tests; full Xmake config/CLI,
engine/server, legacy IPC and config UI/core tests passed. The new settings
feature was also compiled and tested explicitly (Rabbit profile persistence,
CLI parser and UI prerequisite behavior). The actual independent candidate
worker was rerun after the final owned-model/measurement refactor.
## Standalone renderer and authenticated endpoint

`weasel-rs/weasel-renderer` is a Windows executable with embedded status icons
from the common resource manifest. It uses the headless graphics/Vello base
features, not the TIP/CXX panel or preview adapters. For a development build:

```powershell
xmake build weasel-renderer
```

Xmake stages the runnable executable and PDB under
`build/renderer-stage/<arch>/`, intentionally outside the installer payload.
The proposed packaging entry was
`xmake installer --independent-rendering=y --vello=y` (and `portable`),
which is now enabled for the copy-based compatibility presenter described below.

The new Connect message contains only a stream identity, requested transport,
GPU API and mapping capacity; the requester cannot supply a kernel handle.
The renderer owns a per-user/SID, per-logon-session named pipe with an explicit
same-user ACL, rejects remote clients, and authenticates the actual connecting
process ID/session via kernel queries plus its token user SID. It creates both
surface or mapping slots itself and duplicates only read access into that
process. The renderer retains its own write-capable handles. This avoids
trusting numeric handles received from arbitrary injected applications.
A bounded connection quota prevents unbounded concurrent GPU owners.
Unsupported access/integrity combinations must fall back to local Direct2D;
this proof did not exercise AppContainer or elevated/low-integrity clients.

The standalone binary was tested directly as a distinct process on the
development laptop, rather than invoking a child test worker. The client
verified the launched renderer's actual kernel process ID. Both a read-only
DirectComposition surface and a read-only Vulkan BGRA mapping produced actual
candidate pixels; trying to map the returned BGRA handle writable failed,
as expected. The test completed in 8.86 seconds and cleaned up the renderer.
Protocol tests (16) and resource catalog tests (3) passed.

The endpoint was ready for a trusted WeaselServer-supervised renderer launch.
The subsequent compatibility presenter connects the authenticated TIP and the
managed renderer while leaving zero-copy retirement as a separate task.
## Installable compatibility presenter (experimental)

The normal TIP now has a feature-gated authenticated client in
`weasel-platform`. The installed server owns `weasel-renderer.exe` in a
kill-on-close job. The old input request/response remains synchronous and
compatible: a single optional `config.independent_render_mode` field selects
the renderer, but candidate snapshots and Protobuf parsing never go through
the Engine. The TIP uses a Windows threadpool callback (with a held module
reference until return) and a Tokio current-thread transport. No Vello/WGPU
dependency enters the TIP archive in independent builds.

For the first installable variant **both DX12 and Vulkan use the bounded
premultiplied BGRA compatibility transport**, with local Direct2D as
fallback. The client copies a completed read-only slot before returning it
as discarded; the actual local swapchain never sees the mapped slot.
Only the newest exact revision and matching local geometry may be shown.
The native measurement path remains the fallback oracle; moving the last
font measurement out of TIP is a later step. A successful owner-thread
swapchain submission sends a separate `CopyPresented` report; it is not a
slot-release or scanout guarantee. The managed renderer reports its actual
GPU API only after receiving this acknowledgement. The existing GPU-only
DX12 cross-process surface fixture remains valid, but is not enabled in
TIP until safe asynchronous compositor retirement is verified.

Build (no installation is performed):

```powershell
xmake installer --independent-rendering=y --vello=y --flavor=origin
xmake portable --independent-rendering=y --vello=y --flavor=ice
```

The normal package retains legacy Direct2D by default. The independent
package includes the native-architecture renderer plus the x86/x64 TIP as
required, and the experiment is opt-in. Enable Independent rendering,
then choose Direct2D or Vello (DX12/Vulkan). A failed renderer connection,
unsupported host integrity level, missing bundled executable or unmatched
geometry keeps the synchronous input path intact; legacy Direct2D presents
the fallback unless the experimental Disable rendering fallback switch is on. The candidate UI test uses an
isolated registry-independent authenticated renderer path only in test
builds; no production environment override is accepted.

Verified on developer Windows x64 with Intel Arc: both actual backend
paths presented the first and second matching revisions through the
production TIP copy presenter; actual candidate glyph and highlight
pixels on a real non-activating HWND passed, and disabling the mode
returned to the legacy path.

### Real-session follow-up

After installing the first experiment, the actual TIP successfully reported
Vello/Vulkan, but only intermittently; the user saw pending for many frames
and the renderer repeatedly rose from idle to hundreds of MiB. Inspection
confirmed the correct installed x86/x64 DLLs, compiled Rabbit settings, and
the real renderer process. Its memory returned to about 37 MiB after input
stopped while cumulative CPU time exceeded 200 seconds. This is consistent
with short-lived connections repeatedly initializing GPU resources, not
evidence of a monotonically growing leak.

The copy presenter was changed to share one bounded GPU executor across
independent connections. Initially it retained Vello for up to 30 seconds idle
and released it on backend change, GPU failure, or idle expiration. The
resident-device policy below supersedes the idle teardown. The background transport
posts a dedicated value-only owner-thread message rather than relying on
WM_PAINT invalidation, and closes obsolete reads on owner teardown.
The compatibility snapshot carries the exact fallback host frame layout via
typed Protobuf geometry (bounded and validated), so font measurement
differences cannot cause mismatched hit regions. Absolute caret movement
no longer invalidates an otherwise identical image. Diagnostic records
distinguish a rendered-but-unacknowledged frame, an explicit rejected copy,
and actual successful presentation; background transport errors are logged
without candidate text. The developer test endpoint uses an isolated nonce,
allowing actual-process fixtures while the installed renderer remains alive.

On the same Windows/Intel Arc machine the isolated real renderer fixture
measured DX12 first frame 2.989 s and first frame after reconnect 10.93 ms;
Vulkan first frame 176.38 ms and after reconnect 10.49 ms. The fixture
deliberately alters host width from independently measured width, waits for
the dedicated completion message, and tests actual desktop highlight/text,
two revisions, and four fresh connections without touching the installed
renderer. This shows the cost of per-connection device initialization, not
keyboard-event latency. Asynchronous reporting also drains the last
presentation acknowledgement when the originating window closes.


### Candidate-sized memory allocations

The copy presenter negotiates two BGRA slots using the actual host extent
(width × height × 4), rounded up to a power of two with a 256 KiB minimum
and the existing 64 MiB protocol limit. It opens a fresh authenticated
stream on growth beyond the negotiated capacity, retains that capacity
on shrink, and uses the local fallback for unsupported extents. A
396 × 80 candidate window therefore negotiates 256 KiB per slot instead
of 64 MiB. Vello's wgpu device uses the public `MemoryUsage` hint; no HAL
operations or Vello patches are needed.

An isolated x64 Release A/B on Windows 11 build 26300, Intel Core Ultra
5 125H (14 cores, 18 threads), Intel Arc driver 32.0.101.8331, Rust 1.100.1,
Xmake 3.1.3, Vello 0.12.1 and wgpu 30.0.2, launched the same candidate fixture against the actual
baseline 7117ca1 and optimized worker. The test renders two revisions per
connection in DX12, DX12 reconnect, Vulkan, and Vulkan reconnect. Windows
process counters were sampled approximately every 50 ms, filtering the
fixture executable path (not the installed renderer). Peak working set
is the process lifetime peak reported by Windows; private bytes are the
sampled maximum, not a GPU VRAM measurement.

| Metric | Baseline | Optimized |
| --- | ---: | ---: |
| Peak working set | 797.0 MiB | 442.2 MiB |
| Peak sampled private bytes | 757.2 MiB | 414.8 MiB |
| DX12 cold presentation | 3.841 s | 3.112 s |
| DX12 reconnected | 21.41 ms | 21.18 ms |
| Vulkan first presentation | 238.14 ms | 146.00 ms |
| Vulkan reconnected | 21.60 ms | 10.76 ms |

These are individual fixture runs, not statistically established latency
improvements. Both produced real matching candidate pixels. A smaller
manual wgpu allocation range (4–16 MiB) plus two shader initialization
threads gave no further memory improvement (452.7 MiB peak, 4.837 s DX12
cold); the standard memory hint remains preferable. A separate actual
candidate fixture verifies both backends grow from 256 KiB to 512 KiB
and shrink without reopening the stream. Vello's fixed internal working
buffers remain substantial, so this is an optimization, not a claim that
the active GPU renderer has a small memory footprint.


### Strict independent rendering and Direct2D control backend

The optional Rabbit setting `experimental/disable_render_fallback` defaults
to false and is effective only with independent rendering in a build that
contains the presenter. Strict mode never substitutes a local renderer.
While awaiting a replacement image it retains the last successfully
presented independent frame; the new input has no interactive hit targets
until its matching frame arrives. On first presentation with no prior
remote image, policy change, hide or actual failure, the surface is cleared
as needed. Keyboard handling is unchanged; the Settings preview is unaffected. The
renderer status distinguishes `d2d-independent` from local Direct2D and
Vello/DX12/Vulkan. The settings switch can also be changed with
`weasel-config experimental disable-render-fallback set true`.

The renderer-side Direct2D owner creates a headless D3D11/D2D target using
the legacy WARP-first device selection. It reuses the renderer's existing
DirectWrite font/layout and candidate scene, the same native fill, stroke,
text and icon primitives as the legacy panel, and a CPU-readable staging
bitmap. Only completed premultiplied BGRA frames enter the same authenticated
mapping pair and presenter copy/ack path as Vello. No Vello GPU is initialized
when Direct2D is selected. The worker retains at most one active backend and
drops its resources on a switch or failure. At the time of this test, the 30-second idle timeout destroyed Vello; Direct2D
retained the device and font cache but discarded the frame-sized target, staging
bitmap and bitmap icon cache. The resident-device policy below now retains
Vello as well.
The Protobuf Connect and FrameReady messages explicitly carry the requested
and actual renderer, respectively; a new Direct2D request cannot accept an
old Vello frame from an incompatible renderer. Default wire values preserve
the original Vello protocol.

On the same x64 Windows 11 / Core Ultra 5 125H / Intel Arc machine and
toolchain as above, an actual strict TIP-copy fixture used a fresh renderer
process per backend (two connections, two revisions, growth/shrink and
unavailable endpoint with transparent fallback disabled). Windows process
counters were sampled at approximately 50 ms, filtered by the exact fixture
worker executable. These are single-run end-to-end presentation samples,
not keyboard-event timings or direct GPU VRAM measurements.

| Independent renderer | Peak working set | Peak sampled private bytes | Cold presentation | Warm reconnect |
| --- | ---: | ---: | ---: | ---: |
| Direct2D (WARP-first) | 30.18 MiB | 14.79 MiB | 42.14 ms | 10.85 ms |
| Vello / DX12 | 440.90 MiB | 417.96 MiB | 3,134.88 ms | 10.80 ms |
| Vello / Vulkan | 338.94 MiB | 294.11 MiB | 146.52 ms | 10.80 ms |

All three produced actual candidate highlight/text pixels, and the strict
fixture demonstrated that an unreachable producer does not leave the old
image visible. This comparison isolates the renderer/device cost from our
transport and presentation architecture; it does not imply pixel-identical
Vello output or statistically established performance.


### Legacy comparison and event-driven latency measurement

The same real candidate fixture also measures legacy local D2D with its
native window, text/font owner, and renderer, without IPC. Three fresh test
processes produced the following medians:

| Legacy D2D | Cold | Reopen with device and text owner retained |
| --- | ---: | ---: |
| Setup and presentation submission | 37.20 ms | 7.21 ms |
| Paint and presentation submission only | 9.82 ms | 4.64 ms |

The independent fixture originally polled the completion message every
10 ms, which quantized the warm measurements. It now waits for posted
Win32 messages with a deadline using `MsgWaitForMultipleObjectsEx`, then
presents the exact corresponding frame. Fresh worker processes produced:

| Independent renderer | Cold request to submission | Warm reconnect |
| --- | ---: | ---: |
| Direct2D | 34.12 ms | 2.87 ms |
| Vello / DX12 | 3,387.70 ms | 4.91 ms |
| Vello / Vulkan | 129.32 ms | 3.61 ms |

Every run checked real candidate pixels and the strict no-fallback behavior.
The independent timings begin after the host HWND/device/geometry are
ready, whereas the legacy setup measurement includes creating the window
and device when cold. Legacy Present uses sync interval 1; the independent
copy presenter submits with interval 0. These are presentation-submission
measurements, not input-to-photon latency, and the single independent
samples do not establish a speedup over the legacy system.


### Eliminate intermediate blank candidate frames

A 60-fps recording of strict independent Direct2D reproduced complete
candidate-bar disappearance for three captured frames and, on a later
revision, a clipped old bar followed by five blank frames (approximately
50–83 ms) while preedit remained visible. The installed settings confirmed
independent Direct2D and disabled fallback. The cause was the presentation
policy, not the selected renderer: the strict presenter cleared the
swap chain on every missing new revision, and Refresh resized/repositioned
the HWND and visible swap chain before the asynchronous replacement arrived.

The presenter now distinguishes inactive, pending, ready, and failed
states. While pending, the last independently presented surface remains
visible and the native window is neither resized nor repositioned to the
new geometry. Candidate pointer interaction is invalidated until the
matching revision is presented. On a valid ready frame, a size change
creates a replacement composition swap chain rather than resizing the
visible one. Only after the new surface contains submitted pixels does
DirectComposition attach it; the host applies the matching position without
an asynchronous delay. Failure still clears in strict mode or invokes the
local fallback otherwise. A disconnected idle stream may reconnect without
clearing the previous visible frame. Explicit hide discards the visible
remote pixels before reuse.

The real-process strict fixture covered Direct2D, Vello/DX12 and Vello/Vulkan,
including new revision, increase/decrease of candidate extent and mapping
capacity, actual disconnection, and hide. It deliberately deferred consuming
new frames by at least four 20-ms intervals and inspected the desktop for
the previous real glyph/highlight pixels throughout. It verified the
visible content survived staging a replacement swap chain before its
presentation. All six connections passed. This validates the real
presenter and DComp surfaces in isolation; full installed TIP behavior
should additionally be checked in the original typing workflow.


### Native D2D shared composition experiment (no application CPU readback)

The original local TSF path deliberately prefers WARP so it does not load
hardware graphics drivers in injected application processes. That policy
is unchanged. The independent D2D worker now prefers hardware D3D11 and
tries WARP if device creation fails. The earlier WARP-first measurements
above remain historical; they are not the new hardware-worker measurements.

A forced-driver two-process fixture used
`DCompositionCreateSurfaceHandle`, D3D11
`IDXGIFactoryMedia::CreateSwapChainForCompositionSurfaceHandle` with
premultiplied BGRA, D2D drawing directly to the swap-chain bitmap, and
`IDCompositionDevice::CreateSurfaceFromHandle` on the consumer. On Windows
11 build 26300, Intel Arc 32.0.101.8331 **both** forced hardware (Intel Arc)
and WARP (Microsoft Basic Render Driver) worked. Each passed three extents
(128 × 64, 192 × 96, 96 × 48) in two process generations, including
producer termination/restart. Desktop samples matched opaque, 50%-alpha
and transparent reference colors exactly.

The renderer-owned endpoint now accepts the additive experimental
`D2dSurface` transport, requiring Direct2D + Auto API, zero BGRA capacity,
and read-only Composition Surface handles in the consumer. The worker
draws the exact same native candidate scene as its BGRA path directly onto
the D3D11 swap chain. The receiver rejects mismatched transport, renderer
or stride. An isolated actual renderer binary presented candidate glyphs
and highlights at 96 and 192 DPI through the authenticated pipe; the
first surface remained visible while the second was prepared. No GPU
readback, CPU pixel buffer, mapping, or consumer texture upload was needed
in this experiment. Software WARP can still execute graphics on CPU; this
does not prove the driver/DWM internally performs no copies.

Single isolated runs on the same machine showed:

| Hardware D2D worker | Peak working set | Peak sampled private bytes |
| --- | ---: | ---: |
| DirectComposition surface prototype | 78.59 MiB | 61.55 MiB |
| Existing BGRA compatibility path | 81.68 MiB | 57.61 MiB |

The direct experiment sent two frames (96 and 192 DPI); BGRA included
multiple revisions, reconnect and resize. These process peak counters
are approximate and not VRAM or a controlled memory A/B. The direct
producer's first ready notification was 90.68 ms; the second (new 192-DPI
surface) was 16.62 ms. Desktop pixel scanning verifies correctness, but
its duration is not presentation latency. On the hardware BGRA route,
cold end-to-end presentation was 109.60 ms and warm reconnect 3.33 ms;
the strict no-blank resize and pending tests passed.

The direct transport is not yet selected by the installed TIP; the
compatibility path remains the production experimental configuration.
The direct fixture deliberately never reuses a previously displayed
surface or claims premature compositor retirement. Connecting this
transport to the live presenter requires safe resource/lifetime reuse
across revisions and retaining the persistent D2D device, without
regressing the no-flash presentation guarantee.

### Frontend-only renderer preference reload

Settings and CLI still persist the Rabbit-specific values in
`rabbit.custom.yaml` and use the native single-config compiler to rebuild
`rabbit.yaml`. They hold the configuration writer lock, not the Rime
maintenance lock. The new bounded `ReloadRenderPreferences` IPC request carries
the expected compiled mode and priority; the service rejects stale or
unavailable configuration instead of acknowledging an unapplied update.

The new mode is included in normal TSF responses. No session, dictionary or
composition is recreated. The server supervisor asynchronously restarts and
prewarms only the independent renderer when the backend or process priority
changes; toggling strict fallback alone does not restart it. Cold Rime session
creation has its own three-second IPC deadline; ordinary input stays at 500 ms.
### Resident independent devices

After the server has loaded the effective Rabbit configuration, it passes the
selected independent mode to the managed renderer on launch. The renderer binds
its authenticated endpoint before initializing the single shared executor device
on its own STA. Vello submits a tiny offscreen warm-up scene; this does not
publish any candidate or diagnostic presentation acknowledgement. Direct2D
initializes the selected hardware/WARP preference. A disabled independent mode
starts no device, and the unselected Vello/D2D backend is not initialized.

WeaselServer owns the Renderer supervisor. Its dedicated thread waits on the
child process handle and a shutdown event without polling or involving input
IPC. An unexpected exit triggers a restart with the original mode and priority.
Rapid exits or launch failures back off from 250 ms to a maximum of 8 seconds;
a stable run resets the delay. Shutdown takes precedence over a simultaneous
child exit. The unnamed kill-on-close job still owns the renderer if the server
terminates abruptly. The TIP reconnects through its existing authenticated
render transport; it never launches a renderer itself.

The BGRA executor keeps either selected device alive across idle periods and
connections. Direct2D still trims size-dependent surfaces on idle. Vello keeps
its pipelines and cached GPU allocation; this deliberately prioritizes input
latency over idle memory. Backend changes and actual rendering failures can
replace the device; malformed snapshots do not require GPU teardown.

On the Intel Arc integrated GPU (Windows x64 Release), the actual authenticated
TIP-copy fixture initialized each requested Vello device exactly once, presented
a real candidate, hid the window for 35 seconds, and presented again after
reconnecting. Vulkan: 53.29 ms for a request overlapping startup, 4.58 ms after
idle; DX12: 3.03 s for a request overlapping startup, 6.12 ms after idle.
These timings are host request-to-presentation, not keyboard latency. The
DX12 idle sample retained 436.7 MiB total working set, 414.9 MiB private commit
and 297.9 MiB shared GPU memory (0 dedicated); counters are not additive.

### Independent presentation capacity experiment

Two real recordings showed complete removal of the candidate layer during
continuous composition; the preedit itself remained visible. Strict client traces
reported successful presentation, with no hide/clear/device failure between
opening and closing the panel. The 120 FPS DX12 sample had a two-frame gap
at 10.358–10.375 s, near revision 39 (1432→1464 pixel width), out of
35 staged swap-chain replacements. The Vulkan sample showed the same symptom.
This narrows the remaining defect to the common HWND/DComp resize/presentation
transition, not a specific rendering backend.

The isolated experiment reserves a bounded swap-chain capacity in the primary
direction, with secondary-axis growth buckets, distinct from the actual HWND
size and authoritative frame/hit geometry. The transparent unused part of the
target is cleared on each draw. A resize inside capacity preserves the same
composition visual and swap chain; only growth beyond capacity stages a new
chain. Legacy rendering retains the exact-size path. This tests swap-chain churn
with the original HWND positioning order unchanged; real-session comparison
is still required before declaring the reported flicker resolved.

The real DX12 candidate fixture was extended with an opt-in A/B stress mode
(`WEASEL_TEST_FLICKER_STRESS=1`, `WEASEL_TEST_EXACT_CHAIN=1` for the old exact-size
path, `WEASEL_TEST_FLICKER_COUNT` for trial length). It uses the same
non-activating HWND, actual renderer and resize-before-present order in both
variants. A separate sampler reads a known opaque green pixel against a white
reference window; a white sample proves the candidate layer is absent at that
point. It does not synthesize a missing frame or rely on IPC status alone.

* 120 resizes: old chain recreated 120 times, 411 samples, one white gap
  (11.23 ms after resizing); retained capacity created one chain, 416 samples,
  zero white gaps.
* 300 resizes: old chain recreated 300 times, 1079 samples, two white gaps
  (11.96 and 10.95 ms after resizing); retained capacity created one chain,
  1071 samples, zero white gaps. There were no other pixel colors in either run.
* The subsequent real Vulkan session recorded 41 HWND resize operations
  including growth to 2734 pixels, but only one staged surface at startup.
  The user reported improved perceived behavior. These finite trials do not
  exclude every possible window/monitor/driver transition.

### Windows 11 Composition Swapchain: explicit buffer retirement (prototype)

The experiment uses the native [Composition Swapchain
API](https://learn.microsoft.com/en-us/windows/win32/comp_swapchain/comp-swapchain-portal)
on the producer STA, rather than toggling the consumer visual between two
separately attached swap chains. The pinned windows-rs 0.101 bindings and
Windows SDK 10.0.26100 expose IPresentationManager::AddBufferFromResource.
A dedicated hardware D3D11 device uses BGRA support and disables internal
driver threading optimizations, as required by the API. No raw HAL calls
or additional dependencies are needed.

A single shared composition surface handle is transferred into the
producer, and the consumer binds it once with CreateSurfaceFromHandle.
Two GPU-only 192 x 96 BGRA textures are registered with the presentation
manager. Direct2D draws into each texture after its
[available event](https://learn.microsoft.com/en-us/windows/win32/api/presentation/nn-presentation-ipresentationbuffer)
has been signaled; a lost-manager event takes precedence and the wait is
bounded. SetBuffer and explicit SetSourceRect select the current pixels
and exact extent in the same Present. This avoids a new swap chain or
visual attachment for each candidate width. There is no CPU-readable
texture, mapping, pixel payload, or consumer texture upload. Screen
sampling in the test is observation only. This does not promise that
DWM/driver internals never perform GPU copies.

Windows 11 build 26300, Intel Arc, x64 Release: 120 presentations per
producer generation (128 x 64, 192 x 96, 96 x 48 in rotation). Every frame
was checked for opaque, premultiplied half-alpha and transparent pixels.
The first 240-frame run passed with forced termination of the first
producer and normal termination of the second. A subsequent continuous
sampling run observed 732 normal samples in generation one, and 756
samples with zero white and four unexpected colors in generation two
(the values were not logged in that run). Repeating with exact color
logging yielded 740 + 731 samples, zero white and zero unexpected colors.
A final run used a separate fixed opaque green marker, while checking the
red/blue revision and alpha pixels after each present: 879 + 864 samples,
zero white and zero unexpected colors. The four transient unexpected colors
from the earlier run are not yet explained; these trials do not prove every
window transition is flicker-free. The original hardware and WARP DXGI
fixture, 30 ordinary platform tests and strict platform Clippy passed.

Run the ignored two-process test:

    cargo test --release -p weasel-platform --features independent-renderer,independent-presenter composition_swapchain_cross_process_retirement_and_reuse -- --ignored --nocapture

This remains a capability and lifecycle fixture using test patterns; it
does not yet route installed TIP candidate frames through the new API.
Production integration needs a persistently resident renderer-owned
device, authenticated single-surface transport, generation-bound
presentation metadata, bounded pending commands, and safe disconnect/
hide/device-loss handling. Windows versions and drivers without the new
API must retain the existing SharedBgra compatibility transport. The
public API entry point must be loaded conditionally if supporting older
Windows. The current D2D/DX12 surface prototypes and Vello compatibility
paths remain unchanged.

### Persistent GPU composition transport integration

The independent TIP now negotiates the additive PersistentSurface mode for
Direct2D hardware-first on Windows 11 and Vello DX12 (including automatic
Vello preference with an initial DX12 attempt). CPU-first Direct2D and
Vulkan retain the existing SharedBgra path. A failed surface connection
reconnects with SharedBgra and reports the actual backend; local legacy
fallback is still separately controlled by the existing strict option.
Unsupported Windows versions skip the D2D Composition Swapchain attempt,
and capability failure is briefly backed off per TIP process/backend.

The authenticated offer contains one read-only composition handle and
bounded two-dimensional capacity. IPC validates generation, frame and
input revision, actual pixel extent, transport, and presentation report.
The dedicated GPU executor retains one compatible device across sessions,
and owns each persistent target until its connection closes. D2D registers
two GPU-only buffers with IPresentationManager and awaits the system's
available events; DX12 uses public wgpu SurfaceHandle and automatic
swap-chain buffer ownership. Vello rasterizes only the actual frame size;
the GPU premultiplication pass clears transparent unused capacity. The old
double-slot release protocol is not used to claim retirement of either GPU
surface. A small heartbeat detects dead connections without rendering.

The TIP owner keeps its native candidate HWND and the shared logical hit
geometry. It binds a persistent visual only after a matching FrameReady,
then keeps it attached for all revisions within capacity. New producer
submission can update that attached surface before the owner consumes the
matching metadata, so the existing pending-frame policy disables pointer
actions until the matching revision has been applied. FrameReady and
SurfacePresented describe submission and owner attachment, not scanout
timing. Capacity growth retains the old live connection until the new surface
is ready and attached. Explicit hide and legacy/copy fallback detach the
shared surface. No D2D staging-map, CPU pixel payload or TIP pixel upload is
used on the persistent path; DWM or driver copies are not excluded.

Actual x64 renderer and production Rust TIP-adapter fixture on Windows 11
26300 / Intel Arc:
- D2D and DX12: real candidate pixels, exact host geometry, strict hide,
  two connections per renderer, capacity growth and shrink passed.
- First request-to-submission: D2D 84.94 ms; DX12 3.196 s. Warm reconnect:
  D2D 3.25 ms; DX12 8.32 ms. These isolated runs start without prewarm and
  do not measure input-to-photon latency.
- Forced protocol capability rejection: both D2D and DX12 correctly
  reconnected to the BGRA transport, presented two real revisions and
  reported readback (not GPU composition); four connections passed.
- Continuous candidate width changes (120 per backend), one stable
  authenticated stream and visual per backend: 613 D2D / 614 DX12
  desktop marker samples; zero white gaps and zero unexpected colors.
  The local compatibility target was staged once; the GPU surface stayed
  attached. This test is not a proof that every desktop transition is
  flicker-free.
- The new code is still experimental; no installed input method or user
  profile was changed by the fixtures.
- Final IPC/platform/render ordinary tests: 31/47/11 passed, strict Clippy passed. x86 independent-presenter Cargo target checked; ARM64 native toolchain is unavailable on this laptop (link-cplusplus cannot locate cl.exe), so ARM64 requires CI. The Vello retained-area pixel regression also passed.

## Negotiated handle pull for elevated presenters

The original push-only bootstrap requires the renderer to open the actual
named-pipe client with process handle duplication rights. A medium-integrity
renderer cannot obtain those rights for a high-integrity Task Manager. The
renderer still authenticates the kernel-reported peer PID, session and same-user
SID with query-only access when Windows refuses duplication. No ACL or process
priority/elevation is changed.

The new additive v1 fields retain the original pushed recipient-handle
encoding. A presenter advertises Pull capability only if it has duplication
rights on the authenticated, expected renderer process. If Push is unavailable,
the renderer exports separately owned read-only source handles (never its
writable drawing resources). The presenter duplicates them locally with read
rights, acknowledges the exact stream, and waits for confirmation before use.
The renderer holds exports through confirmation, then drops them; incomplete
or rejected transfers release their owned handles. Old peers continue to
negotiate the original Push behavior and safely fall back if unsupported.

```mermaid
sequenceDiagram
    participant T as TSF (High)
    participant R as Renderer (Medium)
    T->>R: Connect (allow_pull_handles)
    R->>R: Authenticate PID/session/SID; push denied
    R->>T: Offer (read-only source handles)
    T->>T: DuplicateHandle from authenticated R
    T->>R: HandlesAcquired(stream)
    R->>T: HandlesConfirmed(stream)
    R->>R: Release export leases
    T->>R: Snapshot
    R->>T: FrameReady
```
