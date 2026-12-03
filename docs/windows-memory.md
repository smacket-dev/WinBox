# Windows memory troubleshooting

If the menu works and the game closes during the first scene load, check
Windows' **Committed** counter in Task Manager under **Performance > Memory**.
It shows current system commit and the limit. Free physical RAM can remain
while committed memory is near its limit. A Windows page file raises that
limit. See [Microsoft's page file guidance](https://learn.microsoft.com/en-us/troubleshoot/windows-client/performance/how-to-determine-the-appropriate-page-file-size-for-64-bit-versions-of-windows).

## Check the failure

In Event Viewer, check **Windows Logs > System** for **Resource-Exhaustion-Detector,
event 2004** near the exit. In the WinBox log, look for `memory allocation of`
or `left to commit`. An application error with `0xc0000409` needs context:
the allocation failure and the system event can identify a Rust out-of-memory
abort. For GPU pressure, check **Dedicated GPU memory** and **Shared GPU memory**
under **Performance > GPU**, and compare them with the application's log.

If commit is near the limit and paging is disabled, open `sysdm.cpl` and go to
**Advanced > Performance Settings > Advanced > Virtual memory > Change**.
Enable **Automatically manage paging file size for all drives**, restart Windows,
and check that the file is active:

```powershell
Get-CimInstance Win32_PageFileUsage | Select-Object Name, AllocatedBaseSize
```

Repeat the same load after restarting. Keep the first and second run's commit
and GPU memory readings so the effect can be checked.

## File-backed CPU mirrors

Use `--set WINBOX_CARD_CPU_FILE=arena` on a direct `winbox play` command
to back the CPU mirrors for buffers accessed by raw title address with
temporary files. This includes the ray-tracing arenas. Use
`--set WINBOX_CARD_CPU_FILE=1` to include eligible two-sided buffers. The
renderer uses submission-owned upload snapshots for both modes. The log
reports how many MiB the temporary files hold.

The files live in the configured cache's `cpu-mirrors` directory and are
deleted when their handles close. Mapping failure falls back to pageable
memory. The option is off by default. It can lower private commit and still
consume physical RAM and disk I/O. VIctory-NVIDIA file-backed mirrors

On November 30, 2026, a Series X ray-tracing run on the RTX 5070 Ti Laptop
logged up to 848 MiB of file-backed arena mirrors. The files were gone after
the process ended. Loaded-scene samples averaged 2.91 rendered FPS with
file-backed arenas and 3.00 FPS with the default backing in the comparison
run. Windows reached 98% committed memory in both runs.

In a follow-up using the `v0.1.0-preview.2` source, the full file-backed
mode reached 2,651 MiB of mapped mirrors. Peak private process memory was
25,184 MiB, down from 27,657 MiB in the earlier stock-upscaler control.
The run averaged 7.68 rendered FPS across 82 loaded-scene samples, with
404 MiB of minimum sampled Windows commit headroom. The control averaged
4.58 FPS and reached 267 MiB. The runs shared a cache and had different
timing, and full file backing remains opt-in.

### December 3 matched Series X ray-tracing comparison

Four 160-second replays used the same `4dea39b` executable
(`CA218FADA330861533669BC92DEDEDE42195750AE4628C781B7CBF7E42FD2EA1`),
title (`E95020B2FA4A721DB3DF59FDECF75621730AC559D8835252F6C3B658D5A08993`),
seed profile, copied save, and controller replay. The first pair ran file
backing off then on; the second ran on then off. The system was Windows 11
build 26300 with an NVIDIA GeForce RTX 5070 Ti Laptop GPU (12,227 MiB VRAM,
driver 621.24), Intel Core Ultra 9 275HX, and 32 GB RAM. Settings were the
Series X Ray Tracing preset, native 2560x1440 rendering, DLSS Quality to
3840x2160, hardware DXR 1.1, 30 FPS cap, and frame generation off.

The table uses telemetry from 80 to 160 seconds. FPS is rendered FPS,
calculated as sample count divided by summed `frame_ms`; frame-time
percentiles use the nearest-index method in the replay summary script.
Stalls count samples above 250 ms and above 1 second. No sample in any run
met the 33.3 ms budget.

| Order and mode | Samples | Average rendered FPS | p50 / p95 / p99 (ms) | >250 ms / >1 s |
| --- | ---: | ---: | ---: | ---: |
| First, `WINBOX_CARD_CPU_FILE=0` | 954 | 11.93 | 78.8 / 123.1 / 169.6 | 2 / 0 |
| First, `WINBOX_CARD_CPU_FILE=1` | 1,031 | 12.91 | 70.5 / 112.0 / 177.3 | 8 / 1 |
| Reverse, `WINBOX_CARD_CPU_FILE=1` | 1,004 | 12.55 | 72.3 / 119.9 / 210.9 | 5 / 0 |
| Reverse, `WINBOX_CARD_CPU_FILE=0` | 1,035 | 12.93 | 72.5 / 112.4 / 193.7 | 3 / 0 |

| Order and mode | Peak private memory (MiB) | Peak dedicated VRAM (MiB) | Peak file-backed mirrors (MiB) | Minimum commit headroom (MiB) |
| --- | ---: | ---: | ---: | ---: |
| First, `WINBOX_CARD_CPU_FILE=0` | 32,561 | 10,339 | 0 | 1,087 |
| First, `WINBOX_CARD_CPU_FILE=1` | 31,480 | 9,995 | 1,704 | 325 |
| Reverse, `WINBOX_CARD_CPU_FILE=1` | 31,703 | 10,474 | about 1,702 | 771 |
| Reverse, `WINBOX_CARD_CPU_FILE=0` | 31,707 | 10,306 | 0 | 943 |

File backing lowered sampled peak private memory in the first pair, but
not the reverse pair; minimum commit headroom was lower in both enabled
runs. Average FPS changed direction across run order, and all four runs
missed the frame budget. No out-of-memory or device-removal errors were
logged, but the harness had to stop each process after its shutdown grace
period and the short captures do not establish a stable memory plateau.
This comparison does not justify enabling file backing by default or claim
a performance or long-session stability improvement. Receipts are kept
outside the repository in `C:\Games\GTA VI\VIceLayer-bench`, under
`winbox-main-4dea39b-fileback-off-control`,
`winbox-main-4dea39b-fileback-on-candidate`,
`winbox-main-4dea39b-fileback-reverse-on`, and
`winbox-main-4dea39b-fileback-reverse-off`.

## Compact submission upload buffers

The default allocator rounds a submission upload to the next 64 KiB when
its power-of-two buffer would exceed the upload cache limit. The renderer
keeps the reusable size classes and frees one-shot buffers after their
submission completes. In a stock 4K ray-tracing launch on the RTX 5070 Ti
Laptop, a 1,117 MiB submission received a 1,117 MiB buffer with compact mode
off. The earlier build allocated 2,048 MiB for a 1,099 MiB submission. These
are per-buffer allocations during load. The new run averaged 4.58 rendered
FPS across 74 loaded-scene samples and had 267 MiB of minimum sampled
Windows commit headroom.

`--set WINBOX_SEND_COMPACT=1` also changes the reusable size classes. Requests
above 64 MiB round in 64 MiB steps through 256 MiB. Larger requests round
to the next 64 KiB boundary and their buffers are released when the submission
completes. The option is off by default. VIctory-NVIDIA upload sizing

In paired November 30 Series X ray-tracing scene loads, a 1,099 MiB request
allocated about 1,099 MiB with the option enabled. A 1,096 MiB request in the
default run allocated 2,048 MiB. System commit came within 1 GiB of its limit
in both runs. Loaded-scene samples averaged 4.74 rendered FPS with the option
enabled and 6.33 FPS with it disabled. The runs shared a shader cache that warmed
between launches.

### Reclaiming unused submission uploads

Under critical Windows commit pressure, the renderer can reclaim cached
submission uploads that have been idle for at least two seconds. Buffers
owned by pending submissions stay live. For equal-sized spares, the allocator
prefers the most recently returned buffer so surplus buffers can age out.
Use `--set WINBOX_SEND_TRIM=0` to disable the sweep. VIctory-NVIDIA upload-cache change

An initial implementation reclaimed every spare at critical pressure. It
released 13.84 GiB across 80 sweeps during a 154-second 4K run with ray
tracing and frame generation off. This is the sum of releases, including
buffers that had to be reallocated in later frames. The run averaged 20.13
rendered FPS with a 4.87 FPS low and 286 MiB of minimum commit headroom.
The disabled run averaged 20.02 FPS with a 9.59 FPS low and 276 MiB of
minimum headroom. The two-second rule replaces that first implementation.

The two-second rule released 552 MiB across 13 sweeps, with up to 256 MiB
in one sweep. The same copied-save benchmark averaged 19.89 rendered FPS
over 108 loaded-scene samples and fell to 11.86 FPS. Minimum Windows
commit headroom was 410 MiB, and peak private memory was 25,233 MiB. The
disabled run peaked at 27,017 MiB. Scene timing and initial commit varied,
so the results verify the reclaim path and describe the observed memory
pressure without isolating its effect on overall throughput.

### Reclaiming completed GPU command preludes

A local experiment also reclaimed completed command preludes from their
separate cache. This is the allocator and short command list that prepare
textures and state before a render list. Only idle entries were eligible.
The second version required five seconds of idle time, kept 32 warm
entries, and retired at most eight per sweep.

The following 4K runs used the same copied save and experimental buffer
refresh settings. Ray tracing and frame generation were off.

| Build | Gameplay samples | Average rendered FPS | Lowest sample | Minimum sampled commit headroom | Preludes retired |
| --- | ---: | ---: | ---: | ---: | ---: |
| Preview 7 control | 110 | 12.82 | 1.85 | 292 MiB | 0 |
| First reclaim experiment | 101 | 8.34 | 2.45 | 443 MiB | 316 |
| Smaller reclaim batches | 117 | 18.39 | 3.51 | 383 MiB | 56 |
| Preview 7 control, run second | 114 | 18.14 | 2.77 | 472 MiB | 0 |

Dropping each smaller batch took up to 2.29 ms. At 5,000–7,000 draws per
frame, the smaller-batch run averaged 19.98 FPS and the control run second
averaged 20.21 FPS. Neither comparison established a repeatable gain in
both frame rate and commit headroom. The release keeps the existing cache
behavior.

### GPU residency during the same 4K replay

Windows GPU process counters were sampled alongside CPU private memory in
three runs of the local `db016c4a` candidate. Each used native 2560×1440
upscaled to 3840×2160, the same warmed cache and copied save, and pacing,
ray tracing and frame generation off.

| Run | Gameplay samples | Average rendered FPS | Minimum commit headroom | Peak private process memory | Peak shared GPU memory |
| --- | ---: | ---: | ---: | ---: | ---: |
| Control | 117 | 19.55 | 447 MiB | 26,552 MiB | 6,806 MiB |
| Close empty replacement lists immediately | 123 | 17.80 | 277 MiB | 26,381 MiB | 6,709 MiB |
| Refresh old command allocators | 123 | 19.72 | 348 MiB | 26,567 MiB | 6,908 MiB |

At the control's tightest commit sample, the process had 8,694 MiB of
dedicated GPU memory and 6,254 MiB of shared GPU memory. The Windows GPU
and process counters describe different accounting views. The totals in
the table are separate peaks and should be read individually. Neither
option raised the measured commit floor.

### Speculative pipeline admission experiment

An isolated build based on `a7784de5` paused speculative pipeline
compilation when Windows commit headroom dropped below 1.5 GiB or an
allocation failed. Pipelines requested by the game stayed eligible.
The first enabled run paused with four early and 1,211 slow pipelines
queued. The warmed enabled run paused with only one slow pipeline queued.

The runs used the same copied save on the Core Ultra 9 275HX and RTX 5070 Ti
Laptop GPU with 32 GB RAM. Each rendered at native 2560×1440 and upscaled
to 3840×2160. Ray tracing, DLSS and frame generation were off. The cache
was reused between launches. Gameplay samples averaged at least 2,500 draws
per frame.

| Guard, in run order | Gameplay samples | Average rendered FPS | Lowest sample | Minimum Windows commit headroom |
| --- | ---: | ---: | ---: | ---: |
| Enabled | 115 | 13.99 | 2.08 | 349 MiB |
| Disabled | 125 | 18.95 | 4.59 | 369 MiB |
| Enabled, warmed | 125 | 20.15 | 8.47 | 508 MiB |
| Disabled, warmed | 124 | 20.04 | 3.07 | 265 MiB |

In the warmed pair, median buffer-copy time at 5,000 to 7,000 draws per
frame was 16.30 ms enabled and 16.55 ms disabled. The warmer runs
had little speculative work and the earlier runs encountered different
pipeline queues. The warmer pair's average FPS differed by 0.11. No gameplay sample
reached 30 FPS. The measurements leave the memory benefit unproven.
The guard remains an isolated experiment.

## Texture streaming reserve

In the current source build, add `--set WINBOX_TEXTURE_KEEP_FREE_MB=1536`
to a direct launch to leave 1,536 MiB of the reported DXGI local memory
budget for allocations such as render targets and scratch buffers. The
reserve applies to the texture queue and to growth of the default texture
pool. Idle texture eviction uses the same target. Foreground textures that
must be available immediately can still grow the pool. The default is `0`.
VIctory-NVIDIA texture reserve

On November 30, 2026, two copied-save runs on the RTX 5070 Ti Laptop used
the same build and the stock 1440p-to-4K ray-tracing profile. Minimum sampled
DXGI headroom was 873 MiB with the reserve and 809 MiB with the default.
Minimum sampled Windows commit headroom was 470 MiB and 419 MiB,
respectively. Loaded-scene averages were 3.96 and 8.50 rendered FPS. The
control ran second with the shared cache, and both runs stalled.

A separate run enabled `WINBOX_HOST_TEXTURE_SWEEP=1` and kept the GPU
reserve at `0`. It reclaimed 165 streamed-out texture copies totaling 18.8
MiB over the run. Minimum sampled Windows commit headroom was 334 MiB and
65 loaded-scene samples averaged 4.07 rendered FPS. This sweep remains off
in the presets.

## A starting profile for 8 GB GPUs

Start with the Series S profile and frame generation disabled to keep the
initial test small. The following command uses the title's upscaler and a
30 FPS cap. Check the startup log's `console` and `switches` line, since saved
F1 preferences can override launcher options.

```powershell
.\target\release\winbox.exe play 'D:\Games\MyDump\Title.exe' --series-s --dlss off --no-framegen-ready --fps 30
```

## Reproduction on 32 GB RAM and an 8 GB RTX 3060 Ti

On Windows 11 with NVIDIA driver 617.14, the Series S configuration above
reached the menu, then exited while loading the first scene. Windows logged
event 2004 before the exit. The system commit limit was 32,686 MiB, with no
active page file. A retry with two pipeline workers reached 32,647 MiB of
system commit while 7,620 MiB of physical RAM was still available. Its next
reported failure was a 2,228,240-byte allocation. Turning off `WINBOX_THIN`
and setting `WINBOX_JOIN_PARTS=1` also reached the commit limit and exited.
The last in-process report before the original exit showed approximately
1,380 MiB of local GPU memory used against a 7,256 MiB budget.

After enabling automatic paging and restarting, Windows reported an active
2,048 MiB page file and a system commit limit of 34,734 MiB. With two pipeline
workers, the same build loaded past the previous crash point and reached the
opening cutscene with audio and subtitles. The highest sampled commit was
30,716 MiB, leaving 4,018 MiB available. The restart also reduced background
commit, so the run measures the combined effect of the restart and paging.

The 3D picture remained black during the observed cutscene. The log reported
over 1,200 pipelines pending and a texture queue blocked by its VRAM budget.
In one sample, 1,815 MiB was reserved for future render targets, while the
driver reported about 4,844 MiB used out of a 4,923 MiB local budget. The run
ended when the window was closed. This result verifies progress past the
allocation failure. Rendering in the cutscene still needs testing.

### Follow-up on the invisible scene

The same checkpoint, with two pipeline workers and frame generation off,
gave these results during the opening cutscene:

| Configuration | Observed result |
| --- | --- |
| Original Series S path after warming 1,561 recorded pipelines | Black picture with subtitles |
| DLSS Balanced, with its own cache | Black picture with subtitles despite successful DLSS dispatches |
| Internal upscaler from #68, default 3,072 MiB target reserve | Black picture with subtitles |
| Internal upscaler, 1,536 MiB target reserve | Black picture even after the unused target reserve went to zero |
| Internal upscaler, 1,536 MiB target reserve, `WINBOX_THIN=0`, `WINBOX_JOIN_PARTS=1` | 3D street scene visible, with dark areas and the texture queue still waiting for room |
| DLSS Balanced, 1,536 MiB target reserve, `WINBOX_THIN=0`, `WINBOX_JOIN_PARTS=1` | Black picture returned. DLSS dispatches continued to succeed |

The internal-upscaler runs with the smaller reserve used the same build and
save, with a cache that warmed between runs. Synchronous recording is a
candidate for reproducing visible output; the test does not isolate it from
that cache history. The Windows commit peak in the visible run was about
32 GiB. The texture queue still reported pressure and later gameplay remains
unverified.

## Related work

- fxceless reports a similar allocation abort during a scene transition with
  32 GB RAM and a 16 GB GPU. An open proposal throttles pipeline workers and
  pauses speculative prewarming as commit headroom falls.
  Report #771,
  proposal #777
- A VIctory-NVIDIA report on a 16 GB RAM machine found pressure on shared GPU
  memory. The author used CPU-mapped VRAM for some buffers. The launcher work
  was later made opt-in and predates the current foxhound base.
  Report #6,
  follow-up #8
- DexNom reports a repeatable game breakpoint after reaching the world on a
  different 8 GB GPU. Matching the failure signature helps separate that
  issue from Windows commit exhaustion.
  Report #104
- Two open proposals on VIctory-NVIDIA address the Series S upscaler and the
  VRAM kept for future render targets. Both can be evaluated separately from
  Windows paging.
  Upscaler #68,
  render target reserve #76
- Another tester saw missing character geometry that returned with `THIN`
  and `JOIN_PARTS` disabled on a different GPU.
  Recording mode #66
