# GPU residency bug journal

## 2026-12-04, descriptors across watch pages

The descriptor mirror split dirty memory at Windows write-watch page boundaries. A descriptor that began on one page and ended on the next could fall outside both jobs. The candidate assigns each affected descriptor to one worker and gives a page-crossing record its own kernel read. The read stays within the host heap's mirrored slot count. Adapted from `@Tristan1019-user` in [Foxhound PR #504](https://github.com/readmet3xt-lab/foxhound/pull/504).

A D3D12 regression test on the RTX 5070 Ti Laptop GPU copied a 16-byte sampler across a page boundary. Before the fix, neither of the two host slots was populated. With the fix, the written sampler was populated and the adjacent slot stayed empty. A separate test covers unordered dirty ranges, overlapping coverage, the host slot cap, and writes to the trailing page of a 16-byte or 32-byte record.

Four 165-second replays used the same system, Series X Ray Tracing settings, copied save and warm cache seed as the baseline below. Each reached the opening room and closed with exit code 0. The logs recorded no out-of-memory or device-removal errors.

| Order | Heavy frames | Rendered FPS | p50 / p95 / p99 (ms) | >250 ms / >1 s | Peak private / dedicated VRAM (MiB) | Minimum commit headroom (MiB) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| First control | 1,198 | 11.84 | 77.1 / 136.9 / 230.6 | 8 / 1 | 30,118 / 10,586 | 459 |
| First candidate | 1,209 | 11.64 | 79.0 / 133.1 / 199.1 | 4 / 0 | 31,052 / 10,726 | 361 |
| Reverse candidate | 1,142 | 11.43 | 79.7 / 138.2 / 273.5 | 14 / 0 | 30,675 / 10,439 | 511 |
| Reverse control | 1,161 | 12.05 | 72.0 / 165.9 / 229.1 | 9 / 1 | 31,699 / 10,246 | 363 |

In the reverse pair, limiting the 80–160 second samples to 5,800–6,599 draws and 2,700–3,300 dispatches gave 12.31 rendered FPS on the candidate and 12.97 on the control. Both averaged about eight dropped direct or indirect calls per frame. The captures differed in camera position. This version remains on the topic branch while the scan for aligned heaps is preserved in a narrower candidate.

The control executable SHA-256 was `A49C20440A1A2C8B82D3E12B8446415D22AB68053F3CD13457FD8C390C1EAD51`. The candidate SHA-256 was `36273E9597C92E5E07BDA02E75646C128FF390315B7812B3ABC075F3D6D1CB34`. The local receipts start with `winbox-descriptor-straddle-20261204-084323` and `winbox-descriptor-straddle-reverse-20261204-084949`.

The narrower candidate kept the existing scan for aligned heaps. Its 165-second replay reached the room and closed normally without an out-of-memory or device-removal message. Its 931 heavy frames averaged 11.41 rendered FPS, with 75.0 ms median, 174.8 ms p95, and 317.5 ms p99. Twenty heavy frames exceeded 250 ms. Peak private memory was 30,407 MiB, peak dedicated VRAM was 10,818 MiB, and minimum commit headroom was 326 MiB. The median workload was 8,848 draws per heavy frame, while both controls were near 6,300. The GPU sampler regression passed independently. A fixed-camera comparison is still needed before merging the candidate. Its executable SHA-256 was `BC3E8D30FDEA7E2A6B7500DBABE90258B062A0D254504CCFC65788174890D515`. The local receipt is `winbox-descriptor-straddle-misaligned-only-20261204-090935-candidate`.

## 2026-12-04, Series X Ray Tracing baseline

WinBox `22e3627` completed a 165-second opening replay on Windows 11 build 26300 with an RTX 5070 Ti Laptop GPU (12 GB VRAM, driver 621.24), an Intel Core Ultra 9 275HX, and 32 GB RAM. Series X Ray Tracing used native 2560×1440, DLSS Quality to 3840×2160, hardware DXR 1.1, a 30 FPS cap, and frame generation off. The isolated profile used a hash-matched opening save, a copied warm cache, and a controller replay beginning at the first presentation request.

The measurement includes 1,251 frames with at least 3,000 draws and exactly one title present. Dividing rendered frames by their summed frame times gives **13.21 FPS**. The median, p95, and p99 were **67.1, 136.0, and 223.2 ms**. All heavy frames exceeded 33.3 ms, six exceeded 250 ms, and the longest took 447.8 ms. Median submission preparation was 35.7 ms and median copyback was 33.1 ms. Telemetry recorded 1,259 dropped direct draws or dispatches and 8,813 dropped indirect calls across the heavy frames.

Sampled peak private memory was 30,985 MiB, peak dedicated VRAM was 10,506 MiB, and minimum Windows commit headroom was 314 MiB. The log recorded no out-of-memory or device removal messages. WinBox handled the close request and exited with code 0 in about seven seconds. The replay measures the opening workload on this build. Long-session stability and Xbox Series X visual parity remain unverified.

The release executable SHA-256 was `A49C20440A1A2C8B82D3E12B8446415D22AB68053F3CD13457FD8C390C1EAD51`. The local receipt is `winbox-bvh-size-copy-20261204-080727-1-answer`.

## 2026-12-04, covered buffer refresh study

Four 165-second replays tested `WINBOX_REFRESH_WITHIN=0,1,1,0` on one release binary based on `22e3627`, with the same hardware, Series X Ray Tracing settings, warm cache seed, and copied save as the baseline above. The candidate adapted the optimization from `@SpaYco` that skips a refresh when earlier requests covered its entire byte range in the same title-write interval. WinBox already skips exact duplicates. [OceanDrive change](https://oceanport.site/SpaYco/OceanDrive/commit/0eb4a1f5d17b6d9482bf5b36645cf85ec0a1e4da)

| Order and mode | Heavy frames in seconds 80–160 | Rendered FPS | p50 / p95 / p99 (ms) | >250 ms / >1 s | Peak private / dedicated VRAM (MiB) | Minimum commit headroom (MiB) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| First control | 790 | 10.60 | 77.6 / 142.7 / 254.2 | 8 / 2 | 31,428 / 10,574 | 424 |
| First candidate | 931 | 12.15 | 78.6 / 112.5 / 164.1 | 1 / 0 | 31,457 / 10,616 | 377 |
| Reverse candidate | 963 | 12.64 | 74.6 / 114.7 / 176.3 | 0 / 0 | 30,448 / 10,704 | 351 |
| Reverse control | 1,010 | 13.02 | 72.3 / 110.0 / 174.1 | 2 / 0 | 29,896 / 10,449 | 363 |

Heavy frames had at least 3,000 draws and exactly one title present. All exceeded 33.3 ms. Median draws varied from 6,271 to 8,621. For the reverse pair, restricting the comparison to 5,800–6,599 draws and 2,700–3,300 dispatches gave median preparation of 36.93 ms on the control and 37.43 ms on the candidate. Median copyback was 34.70 and 35.40 ms, respectively. Both modes averaged about eight dropped direct or indirect calls per frame. All runs closed with exit code 0 and logged no out-of-memory or device-removal messages. The study did not establish a submission-preparation improvement, and the candidate stayed off main.

The release executable SHA-256 was `CE95C1E171BAA01FED4EBAC0FD25DC04396C5225B933C10DDE5D6911B05863AB`. Local receipt names start with `winbox-refresh-within-20261204-081542`.

## 2026-12-03, preview stability and list workers

Four 165-second replays of Windows preview `v0.1.0-preview.1` (`479bc28`) compared eight and twelve command-list translation workers in both orders. The runs used the same executable, a first-present controller tape, hash-matched copies of the opening save, and separate copies of a warmed cache. They used Windows 11 build 26300, an RTX 5070 Ti Laptop GPU with 12 GB VRAM and driver 621.24, an Intel Core Ultra 9 275HX, and 32 GB RAM. The Series X Ray Tracing preset used native 2560×1440 with DLSS Quality to 3840×2160, hardware DXR 1.1, a 30 FPS cap, and frame generation off. SpaYco’s OceanDrive change to eight through twelve workers prompted the comparison. WinBox tested the existing `WINBOX_THIN_THREADS` setting. [OceanDrive commit `b581eef`](https://oceanport.site/SpaYco/OceanDrive/commit/b581eef8feb06f8bf97f4a16bd03dec610c47232)

| Order | Workers | Heavy frames | Rendered FPS | p50 / p95 / p99 | Median draws | Minimum commit headroom | LLVM out-of-memory messages |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| First control | 8 | 901 | 10.52 | 82.3 / 170.6 / 274.4 ms | 6,279 | 214 MiB | 0 |
| First candidate | 12 | 1,028 | 11.17 | 80.3 / 155.6 / 234.1 ms | 8,886 | 338 MiB | 0 |
| Reverse candidate | 12 | 895 | 10.76 | 81.8 / 167.0 / 294.8 ms | 6,485 | 129 MiB | 1 |
| Reverse control, exited early | 8 | 560 | 11.31 | 75.9 / 128.6 / 229.8 ms | 6,384 | 94 MiB | 2 |

Heavy frames had at least 3,000 draws and exactly one title present. Every heavy frame exceeded 33.3 ms. In the overlapping workload of 5,800–6,599 draws and 2,700–3,300 dispatches, the first eight-worker and reverse twelve-worker runs had median submission preparation of 39.33 and 39.17 ms, with median copyback of 32.90 and 33.71 ms. The first pair covered different draw workloads, and the final run dropped substantial rendering work before crashing. The performance effect of twelve workers remains unverified.

The first three replays closed with exit code 0. The final replay exited after 141 seconds. The Windows application log identified `nvgpucomp64.dll` with exception `0xC0000409`, and the replay logged two LLVM allocation failures while WinBox was deferring pipeline builds. The driver call that failed remains under investigation. No replay logged device removal. Local receipts are `winbox-list-workers-20261203-152842-1-thin-8` through `winbox-list-workers-20261203-152842-4-thin-8`.

## 2026-12-03, output-window shutdown

When the swap chain starts before the title creates a window, WinBox creates its own visible output window. The clean `303b4c1` Windows release received `WM_CLOSE` on that window. Windows destroyed it, but the title kept rendering during the 30-second shutdown grace period. The title's hidden window still had the existing lifecycle hook. WinBox now routes close requests from its output window through the same title suspend and exit path. Mandy's [lifecycle change](https://github.com/ProjectLeonida/mandy/commit/a02134a9c60af52b8e0c6bdc6e2fa2bad72e7e75) by `@Andretuta` also distinguishes the title window from other windows. Its hook handles the title window, while this fix addresses WinBox's own output window.

Four 180-second replays used the same executable path, separate profiles from the same warmed cache seed, a hash-checked copy of the opening save, and a first-present controller tape. They ran on Windows 11 build 26300, with an RTX 5070 Ti Laptop GPU (12 GB VRAM, driver 621.24), a Core Ultra 9 275HX, and 32 GB RAM. Series X Ray Tracing resolved to native 2560×1440, DLSS Quality to 3840×2160, DXR 1.1, a 30 FPS cap, and frame generation off.

| Build | Heavy frames | Average rendered FPS | p50 / p95 / p99 | Frames over 250 ms / 1 s | Peak private / dedicated VRAM | Minimum commit headroom |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| First pair, `303b4c1` control | 1,120 | 10.87 | 81.2 / 147.6 / 260.8 ms | 13 / 1 | 31.7 / 10.1 GiB | 372 MiB |
| First pair, output-window fix | 1,350 | 12.09 | 77.3 / 127.3 / 183.3 ms | 4 / 1 | 29.1 / 10.1 GiB | 357 MiB |
| Reverse pair, output-window fix | 1,336 | 11.55 | 77.5 / 131.3 / 189.6 ms | 7 / 1 | 31.2 / 10.3 GiB | 274 MiB |
| Reverse pair, `303b4c1` control | 1,144 | 10.59 | 84.9 / 146.3 / 244.4 ms | 11 / 0 | 31.3 / 10.3 GiB | 350 MiB |

Heavy frames had at least 3,000 draws and exactly one title present within the 180-second measurement window. The replays had different draw workloads. Median draws per heavy frame were 8,851 and 6,263 in the first pair and 8,883 and 6,426 in the reverse pair. Each run recorded about one dropped direct draw or dispatch and seven dropped indirect calls per heavy frame. No heavy frame met the 33.3 ms budget. The logs contained no out-of-memory or device-removal errors. Both builds showed the opening room, and the candidate capture shows dark square patches on the wall.

The candidate suspended the title and saved the pipeline cache after `WM_CLOSE`, then returned exit code 0 within nine seconds in both run orders. Both controls required forced termination. An 85-second candidate replay posted `SC_CLOSE`, the Windows close command, and exited with code 0 within eight seconds.

The control executable SHA-256 was `3343b17be69b22fd51fae6397eb66581c3e2fc1e5d4c257628346107e164bc62`. The candidate was `303b4c1` with this runtime change and executable SHA-256 `682c8eefae5ab5999a0261064f926bcf8d8efdec074d15928d592e9f6004a05c`. Local benchmark receipts are `winbox-main-303b4c1-shutdown-20261203-171332`, `winbox-output-close-candidate-20261203-172213`, `winbox-output-close-reverse-candidate-20261203-173121`, `winbox-output-close-reverse-control-20261203-173443`, and `winbox-output-system-close-20261203-172640`.

## 2026-12-04, zero-length write-combined range cleanup

`title_memory_freed(base, 0)` already resolves the allocation end for cleanup, but the write-combined registry received the original zero length. Its zero-length path removes only a range starting exactly at `base`, leaving interior or split ranges registered after the reservation is released. Mandy PR #2795 by `@hardly-relevant` (commit `f85d1790a7d625ee79370d6a560b8eb2e67564ee`, GPL-3.0) addresses this cleanup gap. WinBox now passes the resolved freed extent to the write-combined cleanup; it does not enable Mandy's optional write-back behavior.

The existing Windows zero-length release test now registers an interior range, a split-tail range, and an unrelated reservation. It failed before the fix because the interior write-combined range remained registered, and passes after the fix with both released ranges cleared and the unrelated reservation preserved. Verified with `cargo test --locked -p winbox-gpu --lib zero_length_release_clears_readonly_and_write_combined_ranges_inside_reservation`.

The release build (`71B05DA13A6DD55607B4E7E2F15D20344BA9F620902A585A5949A57B382E612C`) also completed an isolated 160-second Series X Ray Tracing replay with the same system and settings as the [matched memory comparison](windows-memory.md#december-3-matched-series-x-ray-tracing-comparison). In the 80-160 second window, 1,087 rendered samples averaged 13.59 FPS (p50/p95/p99 66.1/111.5/179.7 ms); one met the 33.3 ms budget, six exceeded 250 ms, and none exceeded one second. Peak process-private memory was 32,970 MiB, peak dedicated VRAM was 10,453 MiB, and minimum commit headroom was 374 MiB. The log had no out-of-memory or device-removal errors. The harness stopped the process after its shutdown grace period, so this is a gameplay smoke check, not evidence of 30 FPS or a long-session memory plateau. Receipt: `C:\Games\GTA VI\VIceLayer-bench\winbox-wc-cleanup-release-smoke-20261204`.

## 2026-12-03, targeted Wave64 fallback preset study

The experiment added `WINBOX_EXACT64=34992f2b65a789a5,7168dd781ca7efb9,71883e40620a567a` to the Series X Ray Tracing preset only. WinBox already contains its Wave64 fallback and exact-LDS translation path; this was a preset-selection test, not a port of XCL's broader [Wave64-on-Wave32 design](https://github.com/xcl-dev/xcl/blob/main/docs/wave64-on-wave32.md). Both current-main and candidate runtime logs translated all three shaders and created host pipelines, so the earlier offline refusal did not reproduce in this runtime comparison.

Four 160-second replays used the same copied opening save, benchmark cache seed, first-present controller tape, and Series X Ray Tracing settings: native 2560x1440 rendering, DLSS Quality to 3840x2160, hardware DXR 1.1, 30 FPS cap, and frame generation off. The system was Windows 11 build 26300 with an NVIDIA GeForce RTX 5070 Ti Laptop GPU (12 GB VRAM, driver 621.24), Intel Core Ultra 9 275HX, and 32 GB RAM. FPS below is rendered FPS; generated frames were off. Heavy frames are at least 3,000 draws and exactly one title present.

| Pair and run | Heavy frames | Rendered FPS | Median / p95 / p99 | Frames within 33.3 ms | Peak private / VRAM | Minimum commit headroom |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| First pair, current main | 6 | 0.20 | 6,324 / 10,287 / 10,287 ms | 0 | 26.1 / 9.5 GiB | 4,529 MiB |
| First pair, candidate | 19 | 0.24 | 3,952 / 19,056 / 19,056 ms | 0 | 27.1 / 9.7 GiB | 4,205 MiB |
| Reverse-order pair, candidate | 1,045 | 11.31 | 80.6 / 125.5 / 197.2 ms | 0 | 32.0 / 10.2 GiB | 245 MiB |
| Reverse-order pair, current main | 1,053 | 11.56 | 77.2 / 131.2 / 252.8 ms | 0 | 30.8 / 10.3 GiB | 492 MiB |

The first pair was too sparse for a performance conclusion. In the reverse-order pair, the candidate did not improve average rendered FPS or median frame time and left about 247 MiB less commit headroom; both runs remained far below 30 FPS and neither logged an OOM or device removal. The candidate's 90-second capture showed the opening room and HUD. The control capture showed a checkerboard patch on a wall, but the views were not camera-matched, so this is not evidence that the candidate fixes that artifact. Memory rose substantially during both runs and did not demonstrate a stable long-session plateau.

No preset change was retained. Revisit the targeted list only with a matched visual capture and a memory-pressure improvement. The earlier experiment cited a VIceLayer commit for the list, but its source repository and license could not be independently verified; no external implementation was copied. Receipts remain outside the repository in `C:\Games\GTA VI\VIceLayer-bench` under `winbox-main-7825422-series-x-ab-{control,candidate}` and the `-repeat` run IDs. Baseline executable SHA-256 values were `EED64E2B9C74055BAE7785A4C09FD0D686F29EDB70A101E58CEA5A9A12E70312` and `CA218FADA330861533669BC92DEDEDE42195750AE4628C781B7CBF7E42FD2EA1`; candidate SHA-256 was `1E101B83C3D0A8D8796C32094B0D1F72CA6F117755497B95EBD3A83136E7109A`.

## 2026-12-02, indirect drop telemetry and full-resolution captures

`crates/winbox-gpu/src/list.rs` missed two paths when counting skipped indirect executions: indirect mesh dispatches and `ExecuteIndirect` calls with an unknown command signature. `crates/winbox-gpu/src/host.rs` also logged all `left_out` drops as ray-tracing passes missing the structure builder, even when the pass used another disabled pipeline. Both counters and the log wording were fixed, `dropped_indirect` was added to the per-frame benchmark CSV, and `WINBOX_CAPTURE` now creates external output directories and supports `WINBOX_CAPTURE_FULL_RES=1` in diagnostics builds.

Three Series X hardware-DXR replays ran from fresh opening saves using the first-present controller tape (`WINBOX_SUBMIT_SPLIT=0`, `WINBOX_LAND_THREADS=4`, RTX 5070 Ti Laptop GPU). All three exited cleanly on `WM_CLOSE` with zero OOM or device-removal errors:

| Run | Heavy frames | Median | p95 | Median `dropped_indirect` | Peak VRAM / Private |
| --- | ---: | ---: | ---: | ---: | ---: |
| Baseline (`main`) | 639 | 74.7 ms | 133.5 ms | — | 10,383 / 30,141 MB |
| Release candidate | 649 | 75.8 ms | 121.9 ms | 4.0 (max 8) | 10,086 / 29,948 MB |
| Diagnostics 4K capture | 756 | 77.8 ms | 125.2 ms | 4.0 (max 8) | 10,095 / 30,312 MB |

In the release candidate's heavy frames, median `prep_ms` was 37.2 ms, median `copyback_ms` was 36.3 ms, and median `card_lists_ms` was 62.8 ms (`waited_card_ms` 22.3 ms), while the diagnostics capture saved 4K gameplay PNGs (`frame-1573.png`, `frame-2003.png`, `frame-2048.png`) cleanly outside the repository.

## 2026-12-02, dedicated submission sender

Two 118-second Series X hardware-DXR replays started from hash-matched runtime profiles and fresh copies of the opening save. The same controller tape used the first-present clock in both runs. The only renderer option that changed was `WINBOX_SUBMIT_SPLIT`, from `0` to `2`. The mode 2 log confirmed that the dedicated sender was active.

| Sender | Heavy frames | Median | p95 | Peak process-private memory |
| --- | ---: | ---: | ---: | ---: |
| Off | 704 | 69.3 ms | 103.9 ms | 29.0 GiB |
| Mode 2 | 573 | 81.0 ms | 122.2 ms | 28.9 GiB |

For the 80–100 second window with 5,900–6,799 draws and 2,880–3,071 dispatches, median frame time was 67.5 ms off and 77.2 ms on. Median preparation improved from 34.2 to 33.1 ms while copy-back rose from 35.9 to 37.3 ms. Both runs closed normally and logged no OOM or device-removal errors. The captures show different animation and lighting, which limits the visual comparison. The launcher keeps the sender off. The sender comparison follows upstream mandy PR #3076.

In the sampled gameplay window the first engine timer advanced 28,339 ms over 28,313 ms with the sender off and 28,811 ms over 28,782 ms with it on. These measurements cover the 30 FPS configuration. Mandy's uncapped timing change was tested upstream at higher frame rates and remains a separate comparison. See upstream mandy PR #3204.

### Tiled water lighting

A third replay kept the sender off and enabled `WINBOX_WATER_LIGHT=1` from the same initial profile. Both tiled water-light shaders translated and created host compute pipelines. Across 621 heavy frames the median was 83.6 ms and p95 was 129.8 ms. In the 80–100 second interval with 5,900–6,799 draws and 2,850–3,149 dispatches, median frame time rose from 67.5 to 81.5 ms and p95 rose from 81.8 to 97.7 ms. The run closed normally and logged no OOM or device removal. The wall crops at 86 and 103 seconds had different lighting and showed no consistent reduction in small dark blocks. The launcher keeps the prior water-light default.

## 2026-12-02, trunk baseline and runtime BCPack tables

The locked `d227bf3` Windows build failed in a clean checkout because `include_bytes!` required an untracked BCPack table. The historical benchmark used the existing local table with unchanged tracked source. The fix loads the same table bytes through the runtime file path and parses them once per process. This follows Foxhound's runtime-loading change and keeps WinBox's existing decoder. [Foxhound runtime loading](https://github.com/readmet3xt-lab/foxhound/commit/ac0c9ad6010b6a87754cb457c5f02b81b8c98670)

The trunk baseline ran on an NVIDIA GeForce RTX 5070 Ti Laptop GPU with 12 GB VRAM, an Intel Core Ultra 9 275HX, and 32 GB RAM. It restored and hash-checked an isolated opening save, then replayed the same controller input with native 1440p, 4K DLSS Quality output, hardware DXR and frame generation off. The 671 frames with at least 3,000 draws and exactly one title present averaged 10.8 FPS (671 frames over 62.26 seconds of summed host frame time). Their median was 86.8 ms and their p95 was 131.5 ms. None met the 33.3 ms frame budget. Peak process-private memory was 29.1 GiB and peak dedicated GPU use was 9.9 GiB. The run reached the bedroom and reproduced the dark squares on the wall. The log had no out-of-memory or device-removal errors through the 118-second timeout.

The runtime-loading candidate built with the checkout-local table absent. A byte comparison found the old table in the historical executable and confirmed its absence from the candidate. The candidate's 722 heavy samples had a 75.3 ms median and 129.3 ms p95. In the 80–100 second window, p95 was 126.8 ms versus the baseline's 120.1 ms. Peak process-private memory was 29.2 GiB and peak dedicated GPU use was 10.0 GiB. The candidate had no logged allocation failure or device removal. The harness stopped its process after the shutdown grace period. Animation differed between the window captures. The pair checks that both binaries reach gameplay with the same save and table data. Timing and visual comparisons need repeat runs before drawing a regression conclusion.

Two later pairs started from independently cloned profiles with the same 11,790 file hashes, including matching warm caches and table data. Both executables ran under the same filename and closed normally in all four runs. Neither logged an out-of-memory error or device removal. Both builds still exceeded the frame budget in every heavy sample.

| Run order | Build | Heavy frames | Median | p95 | p99 |
| --- | --- | ---: | ---: | ---: | ---: |
| Baseline first | Baseline | 801 | 73.7 ms | 130.2 ms | 178.2 ms |
| Baseline first | Runtime table | 805 | 74.2 ms | 130.6 ms | 198.8 ms |
| Candidate first | Baseline | 744 | 80.1 ms | 126.8 ms | 209.9 ms |
| Candidate first | Runtime table | 654 | 76.9 ms | 144.8 ms | 201.9 ms |

In the 80–100 second interval, frames with 6,144–6,655 draws and 2,880–3,071 dispatches had a p95 of 116.6 and 111.7 ms for the first baseline and candidate, and 115.1 and 117.8 ms in reverse order. The matched workload gave mixed frame-time results across the two run orders. The verified improvement is a Windows build that excludes the table data. Series X image parity, sustained 30 FPS, and long-session stability remain open.

Strict workspace Clippy, the asset-policy check, 39 DirectStorage tests, the launcher override test, and all four GDKX shader differential tests passed. The formats suite passed with the table absent. An external-table run also passed 1,076 golden decoder cases and the BC7 dictionary check. The local ZIP and checksum were verified against the locked benchmark executable.

## 2026-12-01, 16-bit texture dimensions

`image_get_resinfo` with D16 set returns two unsigned 16-bit dimensions per destination register. WinBox returned the first dimensions as separate 32-bit values. The GPU regression test observed `[8, 4, 9, 63]` for an 8×4 texture, where the expected result was `[0x00040008, 0x00010001, 9, 63]`. The last two registers keep their original values. The new lowering follows the channel mask before packing, including queries that return an odd number of dimensions. [XCL fix](https://github.com/xcl-dev/xcl/commit/4070ae1d438e7ca928c1dd173d8002adbec656c0)

All ten size tests passed after the change, including the 32-bit control and sparse channel mask. All 21 synthetic compute comparisons between the Xbox GDKX and Windows shader compiler outputs also matched on the RTX 5070 Ti Laptop GPU.

The warmed candidate averaged 17.20 rendered FPS over 111 gameplay samples at native 1440p upscaled to 4K. A same-day Preview 6 control averaged 8.14 over 100 samples, and an earlier Preview 5 run averaged 20.10 over 121. Both same-day runs used the same copied save and experimental buffer refresh settings with ray tracing and frame generation off. Minimum sampled Windows commit headroom was 330 MiB for the candidate and 398 MiB for the control. The runs show how much 4K performance can vary under memory pressure. The shader tests isolate the scope of the fix.

## 2026-11-25, Pacific time

- **15:38, source verification.** The default `Play-WinBox.cmd` and its `fast` selector use the same local release. Its SHA-256 matches the build from `pareto-rtx-fast` at `fabb872`. The live window showed 81.4 ms/frame for an interval with 4,463 draws/frame. This observation has no controlled scene match.
- **15:39, descriptor lifetime and idle pools.** Moved the bindless buffer sweep and its previous ranges onto their owning host heap. A list holds each stride buffer it uses. A deferred sweep verifies the stride buffer identity before reading a heap. The periodic budget check can now drain expired pieces and trim completely free blocks from the texture and upload pools. Busy allocators retry on their next opportunity.
- **15:41-15:42, initial comparison.** Both releases used fresh copies of the same opening save and warmed cache. The first comparison stopped each process when Windows commit headroom dipped below 2 GiB. Neither reached the 1,000 draws/frame threshold. The baseline reported 4,241 MiB of live texture staging, 277 MiB of commit headroom and 7,648 MiB of free physical memory in its pressure log. The first candidate reported 2,870 MiB of staging when it first signaled pressure, at a different frame. Those samples cannot quantify memory savings.
- **15:45, staging admission.** The pressure cap had applied before catch-up tripled the budget, and early prefetch could add its own allowance. On auto settings, the final shared budget now limits speculative staging to 16 MiB/frame under pressure or 32 MiB/frame on a limited-RAM host with at least 1 GiB of live staging. A single texture can cross the limit. Required material bakes keep their existing budget and explicit stage-budget overrides take precedence. The maintenance pass also releases all eligible spare staging blocks under host pressure. Release GPU suite: 329 passed, 34 ignored.
- **15:46-15:48, release comparison on the RTX 5090.** Repeated from the same copied save and the same initial cache with the normal Pareto rendering settings. Allowed transient Windows commit dips and stopped after 15 distinct title-bar intervals with at least 1,000 draws/frame. Baseline median 64.2 ms/frame, candidate 54.8. Both reached 50 ms or better in four intervals. Median draws/frame were 2,868 and 2,839. Peak process commit was 27.15 and 26.12 GiB. Sampled peak whole-adapter use was 18.67 and 17.45 GiB. The two runs progressed at different rates and window capture overlapped part of the baseline, so this pair is directional.
- **15:49-15:50, visual verification.** Window capture confirmed the candidate renders the opening street and characters with textures and colored lighting. In this longer capture run the median was 57.7 ms/frame over 23 heavy caption intervals, six at or below 50 ms. The slowest interval was 566 ms, peak process commit was 28.74 GiB, and sampled whole-adapter use peaked at 19.12 GiB. The original GDI captures returned white surfaces; Windows Graphics Capture returned the game image. PresentMon produced no events in this session, so there is no individual-present latency distribution. The two controlled releases used the same general shader and material paths. Wave64-to-Wave32 translation warnings remain in the logs. Sustained 50 ms/frame and full material coverage remain open.
- **Local build.** The optional launcher selector is `pareto-residency`. SHA-256 `4d5f1e9a0aa6d13c96dfdf69526c3128077588ed4f18df81f16bf3c8b3afc191`. Comparison receipts and window captures are under `../XCL-frame-timing/pareto-residency-comparison` relative to the checkout.
- **15:53, manual run.** Windows returned E_OUTOFMEMORY (0x8007000E) for a series of 64 MiB pool requests and individual uploads as small as 24,080 bytes. Rust subsequently aborted on a 786,432-byte allocation. The pasted log does not identify the Rust allocation site or a particular resource as the initial cause.
- **15:56–15:59, reproducer and repair.** Replayed eight reported upload sizes through the release pool with a failing block allocator. The unpatched test made eight block creation attempts in one burst. Each pool now backs off growth for 500 ms after a failed creation while still reusing space in its existing blocks. An out-of-memory return from host upload or texture allocation interrupts the descriptor texture sweep, leaving interrupted work eligible for retry. The sweep checks available Windows commit at most once per 32 ms, including during a long pass. It defers ordinary prefetch below 4 GiB and bake prefetch below 2 GiB; explicitly bound textures can still request upload memory. GPU unit and device suite: 331 passed, 34 ignored.
- **16:00–16:03, first opening-save retest.** Windows Graphics Capture showed a character, textured buildings and street lighting. The log contained no failed upload-buffer allocations or Rust allocation aborts. The harness timed out during shutdown and lost its timing receipt. The renderer logged a dropped draw due to exhausted dynamic descriptor slots.
- **16:04–16:07, confirmation and install.** From a fresh copy of the opening save, the release ran 135 seconds after the first interval above 1,000 draws/frame and remained live until the harness closed it. Peak process commit was 34.42 GiB; the lowest sampled Windows commit headroom was 1.30 GiB. Zero E_OUTOFMEMORY returns and zero Rust allocation aborts appeared in the log. Across 120 high-draw caption intervals the median was 54.3 ms/frame, with 39 at or below 50 ms. The descriptor-slot warning recurred. Installed and hash-verified the release behind the existing `pareto-residency` selector. SHA-256 `d580328bf90fe54e643dad60c04481d7e4b0d7134b9b6ce70c5e0f5c77ff3cf1`. Receipt and log: `../XCL-frame-timing/pareto-residency-comparison/oom-confirm/`.
- **16:50–18:20, facial deformation & wrapped meshes (`d16` + table strides).** Added zero-sweep table view-kind lookup (`SLOT_TABLE_STRIDES = 252`, `heap_strides`) and dynamic descriptor slot stride population in `descriptor/host.rs`, plus NVIDIA-valid typed integer lowering (`bufferLoad.i32`/`bufferStore.i32` on `VIEW_INTEGER`/`VIEW_SIGNED`). Initially applying typed integer branching to non-`d16` typed loads caused shader regressions; restricting integer branching to `buffer_load_format_d16_*` and `buffer_store_format_d16_*` restored clean shading while keeping `WINBOX_TRANSLATOR` cache-compatible with `tools/cache-pareto` (`made=0`).
- **19:15–20:30, commit-gate starvation & synchronous bake uploads.** Lowered commit reserves (`has_upload_reserve`: 256 MiB bake / 512 MiB non-bake; `has_growth_reserve`: 256 MiB bake / 1024 MiB speculative bindless; pressure entry 3 GiB RAM / 4 GiB commit, recovery 5 GiB / 6 GiB), scoped 64 MiB staging-block growth gating in `pool.rs` (`REST = 2500 ms`) to speculative bindless only, expanded bake detection (`BAKE_GEOMETRY_SHADERS`, `ahead::drain`, `BAKE_PAGE_WRITTEN`), and routed one-shot ped/decoration bake uploads through a dedicated synchronous host list (`BAKE_UPLOAD` / `execute_sync_internal`) with post-upload descriptor publication (`prepare_bake_slot` / `publish_uploaded_slot`). GPU suite: 335 passed, 34 ignored.
- **20:50–21:10, alias-flood experiment reverted & clean release built.** Propagating aliased view maps/unmaps into `REMAPPED` and widening bake lookahead caused 2–4 GiB bake-pass truncations on frames 1368–1369 (`cap_alias_fix_rel`, median 70.5 ms in diagnostics capture, face-mask/shorts regression) and was reverted. Rebuilt clean release binary `target/release/winbox.exe` without the alias flood (SHA-256 `38e99f1b1d6bafda2ff8de74d6566af06bc7e8cab70594d841af01752e501d73`); installation into `Downloads/game/winbox-3d-rtx-pareto-residency.exe` deferred while user-launched PID 13544 holds the file open.
- **21:30–22:28, transmission prefilter Wave32 recovery, texture-starvation & scene-blinking fixes.** Diagnosed four linked regressions on RTX 5090 (32 GiB RAM): (1) `alphaResolve:CS_AlphTransmissionPrefilterMip_610a2fad` (`2da4beb386509b77`) was dropped under Wave32 `without_early_outs` because `resource::Tracer::descriptor()` and `live()` omitted per-instruction `lanes.guards[b][i]` when pruning dead join edges, leaving transmission buffer `0x17dff443d70` zeroed and causing `ptfx_PS_Transmission_aba1527f` (dual-source blend) and transmissive eye/alpha shaders to output black squares / corrupted blending; fixed in `crates/winbox-shader/src/resource.rs` (`WINBOX_WAVE_WIDE` intentionally kept off due to known loop-widening TDR risk). (2) Completed submissions kept `Detached._state` dynamic descriptor slots pinned across `bury_lag()` (`16` submissions) in `host.rs` (`relay_land`, `settle`), exhausting NVIDIA's 262k dynamic slot pool and dropping draws; added `Detached::release_tables()` right on GPU completion plus a `settle_for_fence()` retry in `draw.rs`, and defaulted `WINBOX_INDIRECT_REST=0` in `indirect.rs` so one oversized indirect record does not zero out subsequent draws. (3) Split residency throttling into mild pressure vs. `critical_commit()` (`< 1536 MiB` commit or upload refusal) across `residency.rs`, `texture/ahead.rs`, and `pool.rs` so `WINBOX_UPLOAD_AHEAD`, `64 MiB/frame` prefetch, and one spare staging block stay active under mild 32 GiB pressure instead of stalling tens of thousands of textures on `neutral()`; fixed `descriptor/host.rs` (`prepare_bake_slot`, `publish_uploaded_slot`) and `draw.rs` (`flush_for_bake`) so pending bake slots are never prematurely overwritten with `neutral()` or silently dropped on defer/unmapped pages, and removed false `address=0x0` unordered-SRV warning spam. (4) Scoped `WINBOX_AMBIENT_AIR=1.5` to `pareto-residency` in `Downloads/game/Play-WinBox.cmd` to clear milky indoor ambient haze. Verification: `winbox-shader` lib suite 281 passed, 0 failed, 4 ignored (including new `a_guarded_access_excludes_dead_lane_edges_at_a_join`); targeted `winbox-gpu` suite 20 passed, 0 failed; RTX 5090 `translate --jobs 1 --validate --pipelines` on 154 VFX/particle/eye shaders emitted & validated 43/43 graphics + 96/111 compute pipelines (recovering `CS_AlphTransmissionPrefilterMip`, 0 regressions). Deployed release binary to `Downloads/game/winbox-3d-rtx-pareto-residency.exe`, SHA-256 `37a410b13fcd5ef4cecfe2c27761b7132af64b00019a07c9256529b96892d7da`.
