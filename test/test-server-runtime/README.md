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
