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
