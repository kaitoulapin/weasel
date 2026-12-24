# CXX native bridge experiment

Baseline: 74d410b (feat/rust/modernize-weasel), initial configuration
experiment 65b5229, expanded Server/Engine migration 3144768.

## Scope

- Engine configuration ownership: CXX Box retains the real Rust lifetime;
  typed references, slices, booleans and shared service-state enum replace
  manually marshalled session, policy, presentation timeout and lifecycle calls.
- Server: the native host owns a CXX Box for Runtime and singleton guard;
  startup receives a UTF-16 slice, not a pointer/length pair. Stop retains the
  existing sent-message pumping and callback lifetime contract.
- Config UI: CXX UniquePtr owns the native candidate preview and its thread-bound
  resources. Borrowed strings, typed change slices and a writable color slice
  replace parallel arrays and a manual destroy function. The picker returns a
  typed status/color result.
- Config CLI: setup/elevation/portable launch use typed booleans and UTF-16
  slices, forwarding the native archive through the platform crate to tests and
  consumers. System registration and elevation behavior remains native.
- Xmake uses one CXX generation rule, mapped to four bridge sources, and the
  exact version in Cargo.lock. Generated source and runtime headers are ignored.

The existing callback tables, borrowed request/reply writer, wire codec,
static localization catalog and renderer's synchronous style resolver remain
narrow C ABI interfaces. CXX cannot directly replace arbitrary C++ function
pointer tables; changing these interfaces would impose a redesign rather
than improve ownership. The native engine view must still be accessed under
the original dispatch gate. CXX automates marshaling; it does not prove
foreign lifetime or thread-safety invariants.

## Handwritten boundary reduction

Counting source occurrences of unsafe blocks and explicit no_mangle exports
in the affected Rust paths (not generated code):

| Path | Unsafe blocks before | After | C ABI exports before | After |
|---|---:|---:|---:|---:|
| Engine ffi | 62 | 37 | 23 | 7 |
| Server ffi | 34 | 29 | 9 | 3 |
| Platform preview | 5 | 0 | 0 | 0 |
| Platform setup | 6 | 0 | 0 | 0 |
| Total | 107 | 66 | 32 | 10 |

The original eleven imported raw C declarations for preview and setup are
also replaced. Unsafe-code allowances for these two safe Rust wrappers are
limited to their trusted CXX declaration modules. Foreign callers still
must obey the documented lifetimes and gate for borrowed engine state.

## Performance

Initial config-only comparison (65b5229 vs 74d410b): mean real input and
client decode 121.58 → 121.34 µs; individual config reads added 20–33 ns,
opening/dropping a handle unchanged.

Expanded actual server benchmark (3144768 vs 74d410b), same computer and
librime binary (SHA256 32C905558C822CD10CF1C6B889228C83D9473A6D8ED8410953191E78491841E7).
Six alternating pairs, 9,000 measured keys per round, 54,000 per version,
learning disabled, independent named pipe and profile, same client executable.

| Metric (µs) | Reference | Expanded CXX |
|---|---:|---:|
| IPC average | 103.928 | 106.114 |
| Client decode average | 15.376 | 16.365 |
| Total average | 119.304 | 122.478 |
| P50 | 90.0 | 92.0 |
| P95 | 441.8 | 447.6 |
| P99 | 598.4 | 605.5 |
| P99.9 | 780.0 | 778.2 |

All twelve measured runs: 9,000 handled keys, 1,200 commits, 68,400
candidates, zero decode errors, exact semantic checksum 67eef5b536bfffd5.
Total average +3.17 µs (+2.66%); the unchanged native client decoder itself
varied by 0.99 µs, so do not equate the whole difference with CXX overhead.
This small observed difference does not establish a material user-visible
regression. This measurement excludes final host TSF text editing and DWM
presentation. Raw CSV/logs retained locally in build/perf-cxx-20261224.

## Validation

- x64 and x86 Release real engine/native protocol tests: 11 each.
- x64 Debug native IPC/server lifecycle/response tests: 18.
- x64 and x86 native Setup tests: 7 each.
- x64 and x86 Rust engine, IPC, server, config, CLI and platform tests:
  90 passed per architecture; one pre-existing interactive Explorer broker
  case remains ignored.
- x64 native preview/layout tests: 12; UI/core tests: 35 + 11, including
  real native preview creation, color resolution and teardown through Rust.
- x64/x86 strict workspace Clippy and tracked-file formatting checks.

ARM64 runtime/build and GitHub CI not verified on this computer; real
privileged installation/uninstallation was intentionally not exercised.
Do not merge or publish the experimental branch until the owner approves.

## Complete style snapshot experiment

The native adapter now keeps the CXX-generated `weasel::style_data::Style`
for the base and per-session style. The C++ renderer/TSF retain a native
`UIStyle` projection, refreshed at style changes. The configuration resolver
operates directly on the typed snapshot; its narrow synchronous native lookup
callbacks remain (Windows palette and RimeConfig access). Rust builds legacy
style archives from the same snapshot without a C++ serialization callback.
The original archive field order and separate reserve_mark_space extension
are unchanged.

Comparison against 70c9dcd: identical 588 x 498 premultiplied BGRA frames
for light, dark and alternate system palette (zero differing pixels in each
case), using identical test data and the real Direct2D/DirectWrite renderer.
Frames were read from the composition swap chain immediately before Present
with temporary capture instrumentation, removed afterward. This avoids desktop
capture limitations with DirectComposition; it is a render-frame comparison,
not a full desktop screenshot. The screenshot test now initializes COM.

Validation: x64/x86 release server and TSF builds, x64 config UI,
archive/IPC tests (11 per architecture), style parity (1 per architecture),
preview and geometry (12), core Rust (11), managed format/lint and workspace
Clippy passed. ARM64 was not available locally.
