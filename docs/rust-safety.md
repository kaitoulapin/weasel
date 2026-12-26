# Rust safety boundaries

All Rust workspace members inherit the following from the workspace manifest:

- `unsafe_code = "deny"`: new unsafe blocks, functions, implementations and unsafe attributes are compilation errors by default.
- `unsafe_op_in_unsafe_fn = "deny"`: even inside an allowed unsafe function, unsafe operations require an explicit block.
- Clippy `undocumented_unsafe_blocks = "deny"` and `missing_safety_doc = "deny"`: document why each unsafe operation is valid and the caller contract of unsafe APIs.

Use a scoped `#[allow(unsafe_code, reason = "...")]` only for a documented native boundary. Do not opt an entire application crate out of the workspace policy. Prefer a safe wrapper that validates input and owns resources; callers stay safe.

The allowed production boundaries are:

- weasel-platform: Win32 COM, registry, system, shell, console and synchronization
  adapters and safe notification-window hosting. Optional features keep native archives
  specific to their consumers. Application APIs accept owned or borrowed Rust values.
- weasel-ipc: native pipe transport, single-instance activation transport, and its C ABI.
  Protocol framing remains forbidden from using unsafe code.
- weasel-core: C ABI modules consumed by the remaining C++ TIP. Style parsing
  stays forbidden from using unsafe code.
- weasel-server: the Windows CRT entry point only. Engine and Server C ABI
  exports are confined to explicit legacy test-fixture features, not the
  production executable.

Native test fixtures may explicitly allow the Windows calls needed for isolated tests.
Config and Config UI forbid unsafe code for production compilation; only the isolated test fixtures can opt out. All other application logic stays under the workspace deny rule.

The policy covers workspace code, including tests and build scripts; dependencies outside the workspace retain their own lint and safety policies. `deny` is intentional rather than `forbid`: a deliberate, reviewed boundary can override it without relaxing checks elsewhere.

Run `xmake clippy` after configuring Xmake for the intended Windows architecture. It checks every available workspace crate, feature and test/example target with warnings denied, using the native dependencies and Rust SDK from the configured build. The x64 CI invokes the same check; x86 excludes the unsupported GPUI executable.

## Service window ownership

`weasel-platform::window::owned` owns the HWND on its creating thread, using a
thread-local registry and strong references for reentrant dispatch. Both the
desktop color picker and `weasel-server::service_window` use this owner.
The service keeps its legacy hidden top-level window class and title, rather
than a message-only HWND, so existing discovery and broadcast notifications
remain compatible.

`weasel-platform::system::theme` owns WinRT color subscriptions and palette
queries. Callbacks only post value notifications, and delivery is disabled
before window destruction. The Rust service handles retry timers and uses the
nonblocking dispatch gate for theme and ASCII effects; tray refresh never
holds that gate. The engine actor receives owned actions and pushes owned UI snapshots to the
window thread. No Rime reference or HWND owner crosses this boundary.

## Server runtime ownership

The production executable is built by Cargo using Xmake-managed SDKs and
resource metadata. It does not link the old C++ server host or engine adapter.
The only Rime-facing application API is the safe rime-api crate.

The engine actor creates, uses and drops its EngineRuntime on one thread;
the per-session registry, style cache, policy and response encoder stay with
it. IPC workers send owned requests and receive immutable results. The
service window, notification popup, tray and graphics resources remain
owned by the desktop thread. Platform wrappers use RAII for Windows resources.
The existing synchronous TIP wire protocol and renderer IPC are unchanged.

```mermaid
flowchart TD
    TIP[C++ TSF / legacy client] -->|named pipe| IPC[weasel-ipc transport]
    IPC --> G[weasel-server Dispatcher]
    G -->|owned request| A[thread-affine Engine actor]
    A --> E[weasel-engine: Rime sessions / style / response]
    E --> API[safe rime-api]
    A -->|owned reply| G
    A -->|owned UI snapshot| M[Server mailbox]
    OS[Windows / WinRT] --> PW[platform: OwnedWindow / theme observer]
    PW --> SW[server: service window]
    SW -->|try gate| G
    M --> T[desktop-thread tray]
    M --> N[desktop-thread notification host]
    N --> P[weasel-platform graphics]
    P --> R[weasel-render layout / drawing model]
    SW -->|shutdown| L[listener stop and actor join]
```

The remaining C++ archive adapters live under `test/test-common`, solely
for independent legacy-wire and field-by-field compatibility tests. The
`test/test-server-runtime` replay verifies actual old and new executables.
