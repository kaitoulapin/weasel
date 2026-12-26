# Rust safety boundaries

All Rust workspace members inherit the following from the workspace manifest:

- `unsafe_code = "deny"`: new unsafe blocks, functions, implementations and unsafe attributes are compilation errors by default.
- `unsafe_op_in_unsafe_fn = "deny"`: even inside an allowed unsafe function, unsafe operations require an explicit block.
- Clippy `undocumented_unsafe_blocks = "deny"` and `missing_safety_doc = "deny"`: document why each unsafe operation is valid and the caller contract of unsafe APIs.

Use a scoped `#[allow(unsafe_code, reason = "...")]` only for a documented native boundary. Do not opt an entire application crate out of the workspace policy. Prefer a safe wrapper that validates input and owns resources; callers stay safe.

The allowed production boundaries are:

- weasel-platform: Win32 COM, registry, system, shell, console and synchronization
  adapters; imported setup and preview ABIs. Optional features keep the native archives
  specific to their consumers. Application APIs accept owned or borrowed Rust values.
- weasel-ipc: native pipe transport, single-instance activation transport, and its C ABI.
  Protocol framing remains forbidden from using unsafe code.
- weasel-core, weasel-engine, weasel-server: exported C ABI modules that necessarily
  refer to their own types. These cannot move to a lower-level crate without reversing
  the dependency direction. Style parsing remains forbidden from using unsafe code.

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
holds that gate. The remaining C++ adapter borrows the Rust-owned HWND to
apply effects to the native engine/UI and retains no WinRT subscription.

```mermaid
flowchart TD
    OS[Windows message queue / WinRT notification] --> PW[platform: OwnedWindow / theme observer]
    PW --> SW[server: service_window policy]
    SW -->|try gate| G[server: Dispatcher]
    G --> E[Native engine / style effects]
    SW -->|outside gate| T[Rust tray mailbox]
    SW -->|shutdown| R[server: Runtime]
```
