# Rust safety boundaries

All Rust workspace members inherit the following from the workspace manifest:

- `unsafe_code = "deny"`: new unsafe blocks, functions, implementations and unsafe attributes are compilation errors by default.
- `unsafe_op_in_unsafe_fn = "deny"`: even inside an allowed unsafe function, unsafe operations require an explicit block.

Use a scoped `#[allow(unsafe_code, reason = "...")]` only for a documented native boundary. Do not opt an entire application crate out of the workspace policy. Prefer a safe wrapper that validates input and owns resources; callers stay safe.

The allowed boundaries are the C/C++ ABI modules in core, engine and server, the Windows named-pipe transport and ABI in IPC, server startup/wait adapters, the configuration tool's narrow Win32/registration adapters, and the GUI's single-instance and preview adapters. Native test fixtures may explicitly allow the Windows calls needed for isolated tests. Protocol framing and style parsing remain `forbid(unsafe_code)`.

The policy covers workspace code, including tests and build scripts; dependencies outside the workspace retain their own lint and safety policies. `deny` is intentional rather than `forbid`: a deliberate, reviewed boundary can override it without relaxing checks elsewhere.
