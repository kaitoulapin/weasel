# Vello GPU (Sparse Strips) experiment

Vello GPU is the renamed upstream Vello Hybrid. The optional dependency is
`vello_gpu 0.5.0`, sharing the existing `wgpu 30.0.2`, Peniko and Kurbo version
with Vello Classic 0.12.1. The matching `glifo 0.6.0` glyph API is used for
native-shaped glyph runs. The dependency and backend are absent from normal
builds. See [upstream architecture](https://github.com/linebender/vello/blob/main/ARCHITECTURE.md).

## Scope

```mermaid
flowchart TD
    A[Immutable measured candidate frame] --> B[Shared DirectWrite glyph capture and render scene]
    B --> C[Vello Classic compute]
    B --> D[Vello GPU CPU preprocessing / sparse strips]
    C --> E[Straight RGBA]
    D --> F[Premultiplied RGBA]
    E --> G[GPU conversion / retained DirectComposition surface]
    F --> G
    E --> H[Compatibility BGRA readback]
    F --> H
```

The new path uses exactly the same candidate geometry, text capture, font
axes, native outlines, decorations and status-icon pixels. It uses the
public wgpu API for premultiplied image bindings and avoids multiplying
premultiplied Sparse Strips output a second time. DX12 retains the existing
GPU-direct presentation path; Vulkan retains the existing compatibility
readback. D2D and the original TSF presentation path are unchanged.

Build explicitly with
`xmake f -p windows -a x64 -m release --vello=y --independent-rendering=y --vello-gpu=y`
or `xmake installer --vello=y --independent-rendering=y --vello-gpu=y`.
Sparse installer and portable filenames use the distinct suffix
`-independent-vello-gpu`, avoiding overwrite of Classic artifacts from the same commit.
The installed runtime default is still Direct2D; selecting Vello uses Sparse
Strips in that experimental package. The actual renderer status includes
the algorithm name. Set `WEASEL_VELLO_ALGORITHM=classic` in a test process
to compare the Original Vello algorithm with the same experimental binary.
It is not a new persistent user-profile setting. The normal build remains
Classic when Vello is compiled without this new flag.

## Real candidate-frame benchmark

Machine: Intel Core Ultra 5 125H / Intel Arc integrated graphics, Windows
11 26H2 build 26300.10253, Rust 1.100.1, x64 Release. Fresh process per
backend, identical measured six-candidate input (Hanzi, kana, Hangul,
color emoji, labels and comments), three layouts, 96/144 DPI, transparent
background, rounded corners and shadow. One cold frame and 120 subsequent
frames; all five hardware paths produced the same 544×96, 155×256 and
398×248 measured dimensions. The initial pass measures prepare + GPU render
+ compatibility readback for every backend, **not** end-to-end key latency
or compositor presentation. Memory is process peak working set and private
commit, not dedicated GPU memory. Driver caches remain system-wide.

| Backend | Cold total (ms) | Hot p50 (ms) | Hot p95 (ms) | Peak WS (MiB) | Private commit (MiB) |
| --- | ---: | ---: | ---: | ---: | ---: |
| D2D hardware | 289.88 | 2.53 | 3.58 | 101.29 | 75.66 |
| Classic DX12 | 4164.92 | 5.21 | 7.27 | 554.13 | 522.89 |
| Classic Vulkan | 1097.66 | 2.50 | 3.57 | 360.90 | 309.46 |
| Sparse DX12 | 2025.20 | 1.91 | 2.46 | 251.65 | 207.85 |
| Sparse Vulkan | 648.62 | 1.50 | 2.64 | 189.56 | 135.38 |

Sparse DX12 private commit fell 60.3%, and Sparse Vulkan fell 56.3% compared
with their respective Classic paths. Absolute cold times vary with shader
and driver caching. D2D remains the smallest and cheapest cold path. These
are standalone comparative fixtures, not the user's installed input method.

All five paths preserve the same layout, visual colors, CJK text and emoji.
Classic versus Sparse DX12 premultiplied BGRA differences average only
0.224, 0.214 and 0.175 channel values out of 255 across the three sampled
frames; differences are primarily antialiasing. Sparse DX12 and Sparse
Vulkan produced identical byte fingerprints for all three samples.
The actual pixel comparison is in `build/vello-gpu-comparison/candidate-comparison-labeled.png`.

Run the ignored independent-renderer test
`candidate_backend_benchmark` with Cargo features
`independent-renderer,vello-gpu`, `WEASEL_BENCH_RENDERER` set to
`d2d`, `d2d-cpu`, `dx12` or `vulkan`, and
`WEASEL_VELLO_ALGORITHM` set to `classic` or `sparse`. Launch separate
processes for each selection and use `--test-threads=1`.
Optional `WEASEL_BENCH_OUTPUT` writes the real frame data.
`WEASEL_BENCH_NO_READBACK=1` switches Vello to wait for real GPU completion
without any CPU pixel copy; that is an algorithm-only comparison, not
DirectComposition Present latency.

## Repeat and GPU-completion comparison

A second pass in reverse order (driver caches warmer) confirmed all frame
hashes. The readback repeat gave p50: Classic DX12 2.84 ms, Sparse DX12
1.74 ms, Classic Vulkan 2.70 ms, Sparse Vulkan 1.63 ms. The D2D WARP baseline
was 40.38 ms cold, 2.48 ms hot p50, 38.09 MiB peak WS, 25.89 MiB private.

With no host pixel copy, using the same candidate preparation and waiting
for GPU completion:

| Backend | Cold total (ms) | Hot p50 (ms) | Hot p95 (ms) | Peak WS (MiB) | Private commit (MiB) |
| --- | ---: | ---: | ---: | ---: | ---: |
| Classic DX12 | 3332.25 | 2.05 | 3.14 | 422.17 | 397.80 |
| Classic Vulkan | 125.17 | 1.74 | 2.42 | 326.70 | 282.33 |
| Sparse DX12 | 541.95 | 1.40 | 1.88 | 225.97 | 199.85 |
| Sparse Vulkan | 105.04 | 1.47 | 2.54 | 172.48 | 127.11 |

This isolates algorithm execution, not end-to-end TSF input or actual DWM
window presentation. The desktop was locked during testing. Visual output
was verified from actual rendered buffers; fullscreen application focus
and interactive flicker must still be checked on the user's live desktop.
