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

The candidate's actual application logger can additionally be checked with
`--logging required` (structured log, component fields and file budget) or
`--logging unavailable` (a regular file obstructs the isolated log directory;
all input replies must still match). Neither mode touches the real log folder.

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

Set `WEASEL_BENCH_LOGGING=idle` to test the real, otherwise idle logger, `normal` for one synthetic event per 100 ms, or `burst` (also `1`) for 64 events per 10 ms in the same constrained benchmark process, writing to the disposable log directory. Leave it unset for the IPC-only baseline.

Set `WEASEL_BENCH_EXTENDED=1` for 2,000 requests per stress configuration.
`WEASEL_BENCH_SAMPLES` overrides the per-configuration sample count.
For a native 500 ms transport check, configure Xmake with tests enabled,
build `xmake build benchmark-ipc-priority-client`, and set
`WEASEL_BENCH_NATIVE_CLIENT` to the resulting executable. This uses the actual
Rust MessageClient through a thin test-only CXX adapter and deliberately does not inject keys through TSF into an
application. Each native scenario reports four independent measurements:

- `native_cold`: initial pipe connection and non-mutating Echo, using one
  3,000 ms deadline per attempt. The default is 12 fresh connections
  per scenario, including timeouts; independent trials continue after a
  failed attempt. Set `WEASEL_BENCH_COLD_SAMPLES` to increase the cold sample
  count for dedicated latency studies. The session already exists; this
  measures transport readiness, not dictionary loading or full engine startup.
- `native_warmup`: a separate acknowledged connection for the key experiment,
  not included in the cold distribution or key timings.
- `native_reconnect`: the same handshake after a failed key disconnected
  the channel, counted separately. Zero attempts report zero percentiles.
- `native_key`: actual key attempts on an acknowledged connection, with
  the unchanged 500 ms deadline, including timeouts and accepted late
  replies. A timed-out key is never replayed. An unsuccessful warmup or
  reconnect aborts only that scenario's remaining key attempts; other
  scenarios still run. Incomplete scenarios and non-timeout transport
  errors yield a nonzero exit code after all scenarios are reported.

The fixture verifies these boundaries through the actual native client:
an unanswered cold Echo and key, subsequent independent cold trials,
reconnection without replay, and failed warmup/reconnect handshakes. As in the production transport, a write rejected before issuance
can internally reconnect once; its elapsed time is still a real key attempt.
This is not a complete TSF session-recovery test. The Rust client mode records
receipt, actor queue/execute, reply-worker wake,
client-after-write, and coarse thread CPU time. Results measure scheduling
and transport, not renderer or host application latency.

The Windows IPC contention advisory CI job runs all eight scenarios with
500 native key attempts and 12 fresh connections each against a fresh copy
of the checked-in engine test fixture, with reconnection handshakes measured
separately. All eight reports must contain their expected sample counts.
It records latency percentiles, maximum, timeouts, accepted late acknowledgements
and scenario completion in the job summary and uploads the report
and engine logs, even on failure. The fixture is a reproducible scheduling
baseline, not a substitute for full-size Wanxiang PRO profiling. No latency
threshold or advisory-job result is a release prerequisite. The same CI
entry point can be invoked locally using `xmake build weasel-server-priority-bench`
with the three profile environment variables set.

### Prestarted connection worker (merged 2026-12-30)

The current implementation reserves the next pipe instance before handing off
the current connection to one scoped standby worker. The measurements below
are historical comparisons against the pre-change baseline. A naive prestart
prototype caused 771/1,000 immediate reconnect failures (Win32 ERROR_FILE_NOT_FOUND); the
revised candidate and original both completed 1,000/1,000.

An ABBA transport comparison (840 cold connections, 9,600 hot key attempts,
18 logical CPUs, full-load scenarios pinned at 100%) found no connection
errors or incomplete key groups in the revised candidate. Under 100% load
with a 100 ms inter-connection gap, cold P50 went from 65.060 ms to 0.187 ms
and P95 from 180.288 ms to 76.143 ms. With eight parallel clients, P99 went
from 1,147.262 ms to 958.234 ms. Unpaced full-core burst P95 increased from
179.567 ms to 203.192 ms; extreme two-core contention still produced timeouts
(5/52 original vs 2/52 candidate). These are observations, not latency gates.

Resource A/B (fresh processes, 32 held connections, 20,000 keys per run):
one extra idle thread/handle, approximately 52–56 KiB additional private
commit and 36–40 KiB working set, no observed additional idle CPU time.
Uncommitted stack address space and kernel memory are excluded. Hot key P99
ranges overlap (15–20 µs). The real Rime fixture and native lifecycle tests
also passed. No protocol, timeout or input priority policy was changed.


Use `--renderer-lifecycle build/renderer-stage/x64/weasel-renderer.exe` with an independent-rendering candidate to verify disabled startup, three real hot enable/disable cycles, the renderer process exit, and unchanged legacy input replies. The isolated fixture uses the default Rabbit D2D CPU-first mode and never launches or stops the installed input method.
