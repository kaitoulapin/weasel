# Vello resource and allocator tuning

Experimental branch layered on the Sparse Strips comparison. The device
and renderer remain resident; these changes never tear them down because
the candidate window is hidden.

## Root cause of the memory footprint

The public wgpu allocator report was collected after actual GPU completion
on the exact same candidate corpus and machine as
[the Vello GPU experiment](vello-gpu-experiment.md).

| Classic Vulkan buffer | Live allocation |
| --- | ---: |
| `vello.lines_buf` | 48 MiB |
| `vello.segments_buf` | 48 MiB |
| `vello.ptcl_buf` | 32 MiB |
| `vello.tile_buf` | 16 MiB |
| `vello.seg_counts_buf` | 16 MiB |
| `vello.blend_spill` | 4 MiB |
| `vello.info_bin_data_buf` | 1 MiB |
| **Total seven buffers** | **165 MiB** |

Classic Vulkan had 169.57 MiB live allocations and 188 MiB reserved
in the GPU-only run; Sparse Vulkan had just 7.36 MiB live and 12 MiB
reserved. Classic DX12 had 171.12 MiB live / 188.31 MiB reserved,
Sparse DX12 8.06 MiB / 28 MiB. These are allocator-managed resources,
not the sum of physical GPU memory or Windows process-private commit.
Intel Arc's UMA does not itself explain these fixed work buffers.

The upstream Vello 0.12.1 `vello_encoding::BufferSizes::new` explicitly
describes its fixed sizes as hand-picked for large sample scenes including
Paris-30k. This is independent of the candidate window's tiny pixel count.
Its optional bump estimator does not yet estimate every buffer or integrate
the glyph cache. The experimental async path also contains a TODO for retry
on overflow. We deliberately do **not** impose smaller hard limits or
modify a registry copy of Vello: doing that without overflow recovery can
silently produce incorrect GPU output. Sparse Strips is the safer way to
avoid these work buffers entirely.

## Retained changes

- Reuse the most recent exact-size intermediate texture, bounded at 8 MiB.
  The previous sampling/presentation has already been submitted on the
  same queue before the source can be written again.
- Reuse a completed and unmapped staging buffer on the readback path only.
  It is retained at most 8 MiB and discarded on any failed map/readback.
- Reuse the Sparse scene's CPU allocations for unchanged extents. Large
  scenes do not retain this cache. Normal independent GPU presentation
  stays free of CPU copies, including the 8×8 device prewarm.
- Use a 4–16 MiB block range for **Sparse Vulkan only**. Across three
  alternating trials it saves about 12 MiB private commit on top of resource
  reuse while maintaining warm-frame timing. Classic retains MemoryUsage.
  Sparse DX12 retains MemoryUsage by default because the smaller blocks
  showed cold-initialization variability and a smaller benefit.
- Keep Classic shader initialization's upstream thread heuristic: explicitly
  choosing 1/2/4/8 returned 5.80/3.83/3.03/2.85 s of DX12 init against
  approximately 2.63–2.75 s for the heuristic.

Three alternating no-readback trial medians (candidate prepare + actual GPU
completion, not DWM presentation):

| Sparse backend / allocator | Private commit MiB | p50 ms | p95 ms | cold total ms |
| --- | ---: | ---: | ---: | ---: |
| DX12 MemoryUsage | 199.85 | 1.31 | 2.14 | 533.06 |
| DX12 4–16 MiB | 187.54 | 1.35 | 2.08 | 975.33 |
| Vulkan MemoryUsage | 110.93 | 1.30 | 2.17 | 101.17 |
| Vulkan 4–16 MiB | 99.04 | 1.30 | 1.81 | 105.17 |

The final resident/prewarm Vulkan run reduced private commit from 132.27 to
98.89 MiB, p50 remained 1.38/1.37 ms, and p95 went from 3.03 to 1.77 ms.
Cold total was 105.15/103.41 ms. The absolute driver timings vary across
runs; resource reuse itself is a modest optimization, not the main memory
win. On DX12, the GPU-only prewarm avoids mapping and leaves the device live.

## Regression gate

The four Vello backend/API combinations compared 12 actual mixed-language
candidate buffers at ordinary dimensions byte for byte, with zero differences
before/after reuse. A larger stress corpus uses six layouts (including all
three fullscreen variants), 96/192 DPI, wrapping, long mixed CJK and Latin
text, family/flag emoji and real shadow/composition alpha.

47 of 48 initial stress fingerprints were exactly identical. The remaining
Classic/Vulkan fullscreen-vertical-text 1600×1000 sample had three channels
differ by one bit level even **between repeated unoptimized baseline runs**;
three tuned runs exactly reproduced the first baseline. All other stress
cases were exact. No visible or logical discrepancy was introduced by the
tuning.

The isolated harness retains A/B controls in the experimental Vello GPU
build: `WEASEL_VELLO_TUNING=baseline` disables reuse and default Sparse
Vulkan block tuning; `WEASEL_VELLO_MEMORY_BLOCKS=4:16` specifies a block
range and `standard` restores MemoryUsage; `WEASEL_VELLO_INIT_THREADS=4`
changes only Classic shader initialization. `WEASEL_BENCH_ALLOCATOR=1`
prints device allocation reports. `WEASEL_BENCH_PREWARM=1` measures the
resident startup path. These are test-process environment options, not
persistent Rabbit settings.

## Second pass: Hybrid DX12 descriptor heap and shared native fonts

Measured on the same Intel Core Ultra 5 125H / Arc integrated GPU, Windows 11
build 26300.10253, Rust 1.100.1, x64 Release, Vello GPU 0.5.0 and wgpu 30.0.2.
The renderer and device remain resident. No HAL calls, new dependencies or
changes to the installation/IPC are needed.

The wgpu public `Limits::max_non_sampler_bindings` defaults to 1,000,000;
its documentation specifically warns about the system RAM impact of DX12 on
integrated GPUs. The DX12 HAL uses this limit as the descriptor heap capacity
at device creation. On the same 121-frame workload, 65,536 / 16,384 / 4,096
bindings reduced private commit from 199.7 MiB to roughly 142.6 / 139.5 /
138.8 MiB without changing the 8.50 MiB of live allocator-managed resources.
The savings are measured before the first real frame; much of the earlier
DX12/Vulkan gap was the descriptor heap, not a shader allocation.
We retain 32,768 descriptors for the serial candidate workload, leaving
headroom over the smaller successful caps. Classic keeps its default.
The 4–16 MiB wgpu allocation block policy now applies to both Sparse backends:
with 32,768 descriptors, DX12 private commit drops from 140.7 to 128.4 MiB.
Smaller 2–8/1–4 MiB ranges did not improve steady-state allocation on either
API. The SDK DXC experiment consumed more memory (133.45 MiB) than the default
compiler with copied fonts (~128.5 MiB); retain wgpu's default compiler.

The second finding is independent of the graphics API: the candidate
workload retains 38,494,096 bytes (36.71 MiB) of font blobs, exactly two files
(Microsoft YaHei and Segoe UI Emoji). The old code copied the complete
DirectWrite file fragments into the process heap. In the Vello GPU build,
retain a reference-counted RAII lease of the system local font loader's
read-only fragment instead. The final owner releases the fragment before
releasing its stream. Arbitrary custom loaders retain the owned-copy path.
This is intentionally confined to the Windows native font adapter; the
render crate still forbids unsafe code. The SDK explicitly documents
[concurrent stream access](https://learn.microsoft.com/en-us/windows/win32/api/dwrite/nf-dwrite-idwritefontfilestream-readfilefragment);
windows-rs marks IDWriteFontFileStream Send + Sync. The wrapper does not
expose a mutable byte slice or allow custom loader leases to cross threads.
The unit test checks the bytes against the actual local font file, releases
factory/file references, then reads and drops the final Blob on another thread.

Same render corpus, private commit (MiB), GPU completion without readback:

| Backend | Prior | Descriptor + blocks | Shared fonts (3-run median) | Saved vs prior |
| --- | ---: | ---: | ---: | ---: |
| Hybrid DX12 | 199.85 | 128.43 | 91.72 | 54.1% |
| Hybrid Vulkan | 99.04 | 99.04 | 62.14 | 37.3% |

With the shared fonts, post-prewarm first-frame median fell from 30.54 to
12.05 ms (DX12) and 30.37 to 11.80 ms (Vulkan). Warm p50 in the three
alternating font trials stayed about 1.4 ms. Process total working set was
about 83/72 MiB respectively; this is distinct from private commit and GPU
memory. The actual CPU readback path separately measured 204.76 -> 96.41
MiB DX12, 103.74 -> 67.07 MiB Vulkan. All 30 sampled BGRA buffers (3 ordinary
and 12 stress scenes per API) matched prior bytes exactly; 1,210 GPU-only
frames per API, 2,420 total, finished with 92.03/62.39 MiB private commit.
The stress corpus covered six layouts, 96/192 DPI, full-screen, mixed
CJK/Latin, wrapping, emoji families and flags. These are isolated benchmarks,
not input-to-photon timings or proof of no desktop flicker.

Reproduce the historical tuning settings with `WEASEL_VELLO_DX12_BINDINGS=1000000`,
`WEASEL_VELLO_MEMORY_BLOCKS=standard` for DX12 (4:16 for Vulkan), and
`WEASEL_VELLO_FONT_COPY=1`; compare with all three unset. The ignored
`candidate_backend_benchmark` takes `WEASEL_BENCH_CYCLES=10` for repeated
layout/DPI cycles and emits stage memory and font cache counters. No settings
are persisted to the Rime user directory.
Classic with the same experimental feature compiled also shares the native
font lease: another 30 ordinary/stress samples were byte-identical on DX12
and Vulkan; readback private commit fell 417.72 -> 379.38 and 294.74 ->
257.78 MiB respectively. Its fixed rendering buffers and descriptor limit
were deliberately left unchanged. In total 60 before/after samples are
identical. The platform suite (28 passed), isolated strict Clippy, workspace
all-feature Clippy, xmake Lint and actual renderer build passed. The desktop
was locked; actual interactive composition presentation was not reverified.