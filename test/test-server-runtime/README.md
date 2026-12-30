# Server runtime A/B regression

Build the baseline and candidate for the same Windows architecture. Keep
their original `WeaselServer.exe`, `rime.dll`, and `WinSparkle.dll` together;
run from the repository root:

```powershell
python test/test-server-runtime/compare.py <baseline-exe> <candidate-exe>
python test/test-server-runtime/compare.py <baseline-exe> <candidate-exe> --notices
```

The first invocation compares 40 actual legacy IPC replies, normalizing
only process-specific session IDs in successful start-session acknowledgments.
It includes two sessions, key processing, Preview All, selection/highlight,
page changes, focus, maintenance/reconnect and shutdown. The optional visual
test opens two genuine Server status tips over a fixed black background,
compares their placement and RGB pixel hashes, and checks their automatic
hide. It requires an interactive Windows desktop; a small test background
is visible only during the captures. The installed input method is not
restarted, queried, or modified.

Both modes use a synthetic Rime profile and disposable executable copies
with isolated pipe, mutex, window-class and registry names. Each run
retains the JSON and (for visual tests) BMP evidence below
`build/server-runtime-ab/`.

Initial migration baseline: `86292b7` (Windows 11 x64, Intel Arc, release,
same synthetic data and D2D local presentation). Results: 40/40 byte-identical
IPC replies; both ASCII and Chinese notification windows 88 × 88 pixels,
matching all 7,744 RGB pixels per window, matching geometry and auto-hide.
The old Server's notification was not visible when invoked from its pipe
worker; exercising its owner-window tray command produced the reference
frames. The migrated Server dispatches window effects to the owner thread.

## CPU contention and input IPC deadlines

The opt-in `runtime::actor_priority_bench::input_actor_priority_under_contention`
Rust test uses the real engine frontend on its thread-affine actor, isolated
named pipes and a two-logical-CPU affinity mask. It never starts or contacts
the installed IME. Set `WEASEL_BENCH_SHARED`, `WEASEL_BENCH_USER`, and
`WEASEL_BENCH_LOG` to a shared data directory and a **disposable** copy of a
user profile and log directory. Use the same librime/WinSparkle SDK and Rust
build settings as the server. Run only this ignored test, not the full suite:

```powershell
cargo test --manifest-path weasel-rs/weasel-server/Cargo.toml --release --features desktop-host,independent-rendering,tsf-diagnostics --lib input_actor_priority_under_contention -- --ignored --nocapture --test-threads=1
```

Set `WEASEL_BENCH_EXTENDED=1` for 2,000 requests per stress configuration.
`WEASEL_BENCH_SAMPLES` overrides the per-configuration sample count.
For a native 500 ms transport check, configure Xmake with tests enabled,
build `xmake build benchmark-ipc-priority-client`, and set
`WEASEL_BENCH_NATIVE_CLIENT` to the resulting executable. This uses the actual
C++ PipeChannel and distinguishes accepted late replies from timeout errors;
it deliberately does not inject keys through TSF into an application. The
Rust client mode records receipt, actor queue/execute, reply-worker wake,
client-after-write, and coarse thread CPU time. Results measure scheduling
and transport, not renderer or host application latency.

The Windows IPC contention advisory CI job runs all eight scenarios with
500 native requests each against a fresh copy of the checked-in engine
test fixture. It records the latency percentiles, maximum, timeouts and
accepted late acknowledgements in the job summary and uploads the report
and engine logs, even on failure. The fixture is a reproducible scheduling
baseline, not a substitute for full-size Wanxiang PRO profiling. No latency
threshold or advisory-job result is a release prerequisite. The same CI
entry point can be invoked locally using `xmake build weasel-server-priority-bench`
with the three profile environment variables set.
