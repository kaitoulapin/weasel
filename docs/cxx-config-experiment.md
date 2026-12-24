# CXX configuration bridge experiment

Baseline: 74d410b (feat/rust/modernize-weasel).

This experiment replaces the five hand-written C ABI entry points for
configuration open/drop and integer/boolean/string reads. The C++ host
owns a CXX Box and borrows a configuration only for the existing renderer
callbacks; Rust retains the configuration lifetime. Existing wire format,
renderer, and service dispatch are unchanged.

Xmake pins the generator to Cargo.lock and compiles its generated C++ source.
The generated files stay in the ignored build directory.

Measured source changes (physical lines, before/after):
- Rust config bridge: 121 → 97, 12 hand-written unsafe blocks → 0.
- C++ config bridge header: 46 → 36. The style reader still adapts the
  shared native callback interface used by the preview.
- New Xmake generation/integration: 41 lines, in addition to the small
  edits to existing rules and the borrowed rendering callbacks.
- Cargo.lock adds seven package-version entries (including generator and
  build tooling).

x64/x86 Release real engine C++ tests (11 each), Rust engine tests (13 each),
and strict workspace Clippy pass; the final scoped callback test is also
checked on both architectures. Formatting passes. ARM64 runtime, CI and
full input performance have not been remeasured.

The ownership API is substantially safer to express, but the isolated
replacement alone does not shrink the whole codebase after adding the
generator. The remaining C++→Rust callback interfaces still need explicit
lifetime contracts, and CXX cannot directly replace their C++ function
pointer tables. Keep this branch experimental until a larger migration
justifies the one-time build integration.
