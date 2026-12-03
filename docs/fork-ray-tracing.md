# Ray tracing in this fork: what the title does and what has been built

## Ray tracing off benchmark

The `v0.1.0-preview.3` source was tested on the RTX 5070 Ti Laptop with
the 540p Series S profile, DLSS Performance, and frame generation disabled.
The run disabled the ray-tracing builder and kept ambient and ambient
specular lighting enabled. It used the existing laptop cache and a copied
save.

| Loaded-scene window | Samples | Average rendered FPS | Lowest sample |
| --- | ---: | ---: | ---: |
| All loaded-scene samples | 139 | 24.90 | 4.40 |
| Seconds 55–130 | 73 | 26.74 | 19.98 |
| After second 130, with at least 9,000 draws per frame | 20 | 19.35 | 4.40 |

Peak private process memory was 21,023 MiB. The minimum sampled Windows
commit headroom was 3,130 MiB. The run reached its 186-second time limit
without a device-loss report. Two captures showed the player and the
surrounding scene. In a diagnostic repeat, hundreds of the skipped calls
were identified as dispatches of the disabled ray-tracing builder. The
release log includes those in the total drops but omits them from the
intentional-skip subtotal. The diagnostic repeat also showed dropped calls
while first-use compilation was still in progress. Consistent 30 FPS and
clean rendering throughout gameplay remain open.

Enabling recurring partial-buffer read reuse in a separate replay of the
same save averaged 24.47 rendered FPS across 134 loaded-scene samples.
The lowest sample was 12.47 FPS. Scene timing and draw counts differed
between the runs, so reuse remains off for this 540p profile.

With `WINBOX_MAP_ONCE=1`, Preview 4 averaged 26.13 rendered FPS across
141 loaded-scene samples at 540p. The slowest sample fell to 1.70 FPS.
The comparable 5,000–7,000-draw window at seconds 55 through 105 averaged
28.78 FPS, compared with 27.29 FPS in the earlier Preview 4 run below.
The mapping option shares locks across one mapping call. It remains opt-in
while the frame-time spikes and scene variation are being investigated.
VIctory-NVIDIA mapping change

With page mapping batched in both Preview 5 runs, twelve refresh workers
averaged 26.22 rendered FPS over 141 loaded-scene samples. Eight workers
averaged 25.23 FPS over 135 samples. The lowest samples were 10.92 FPS and
11.47 FPS. The comparable mid-run draw band averaged 28.13 and 27.63 FPS.
The earlier eight-worker Preview 4 run averaged 28.78 FPS in that band,
and the busier section of the twelve-worker run averaged 20.99 FPS.
The launcher retains eight workers.

The small-texture residency fix was tested on the same 540p ray-tracing-off
profile in two three-minute runs. The enabled run reached at least 256
early host-copy requests. The control used `WINBOX_UNORDERED_NOW_KB=0`.

| Small-texture copies | Loaded-scene samples | Average FPS | Lowest sample | Minimum Windows commit headroom | Peak private memory |
| --- | ---: | ---: | ---: | ---: | ---: |
| Enabled | 139 | 25.33 | 11.35 | 1,775 MiB | 23,828 MiB |
| Disabled | 143 | 23.19 | 9.41 | 3,135 MiB | 21,284 MiB |

From seconds 55 through 105 at 5,000–7,000 draws per frame, the averages
were 27.29 FPS enabled and 26.74 FPS disabled. Both runs reached their
time limit without device loss. Scene timing differed, and the two window
captures showed different views. The runs did not verify the specific
terrain artifact or the fix's memory impact at 4K. [foxhound texture residency fix](https://github.com/readmet3xt-lab/foxhound/commit/86ed7372083f2c837dee11b5947ada5d7a45dc12)

### Native 1440p upscaled to 4K with ray tracing off

Two preview 4 runs used the Series X 2560×1440 scene profile and presented
at 3840×2160. Ray tracing, DLSS and frame generation were off. The second
run enabled `WINBOX_CARD_CPU_FILE=1`. Both runs used early write watch,
the same executable, one copied-save reference and the existing cache.

| CPU mirrors | Loaded-scene samples | Average FPS | Lowest sample | Minimum Windows commit headroom | Peak private memory |
| --- | ---: | ---: | ---: | ---: | ---: |
| Default | 109 | 20.20 | 11.21 | 284 MiB | 25,453 MiB |
| File-backed | 107 | 20.32 | 1.51 | 608 MiB | 24,037 MiB |

At 5,000–7,500 draws per frame from seconds 55 through 105, the averages
were 21.49 FPS and 21.57 FPS. The file-backed run mapped up to 1,765 MiB
into temporary files, which disappeared after exit. Both runs reached
their time limit without device loss. Scene timing differed, and paging
and low commit headroom still occurred. File-backed mirrors remain opt-in.

### Empty command-list reuse in Preview 9

The game's Reset call counted as a recorded command. That made an empty
replacement list look modified, which forced an extra close and reset.
Preview 9 keeps the recording counter intact on Reset and still resets
the game's binding state. A regression test exercises the title's list
creation, close, detach and reset path.

Each run used the same copied save and warmed cache at 2560×1440 upscaled
to 3840×2160, with ray tracing, DLSS and frame generation off. Reuse counts
are averaged across gameplay windows with at least 200 new host lists
per frame.

| Run order | Gameplay samples | Average rendered FPS | Lowest sample | Empty lists reused per frame | Minimum Windows commit headroom |
| --- | ---: | ---: | ---: | ---: | ---: |
| Preview 9 candidate | 116 | 12.14 | 2.64 | 238.8 | 436 MiB |
| Preview 8 control | 122 | 18.25 | 3.42 | 0.0 | 388 MiB |
| Preview 9 candidate, repeated | 118 | 19.94 | 3.21 | 238.4 | 271 MiB |

At 5,000–7,000 draws per frame the averages were 12.67, 20.25 and
20.19 FPS, across 33, 35 and 42 samples. The replays verify the reuse
path. Run-to-run variation and low commit headroom leave the effect on
overall FPS and stability unproven.

### Preloaded 4K replays

Preview 9 originally queued 3,910 previously used pipelines in the driver
warm-up and 6,860 pipelines in the final library pack. The library pack
finished in 1,122 seconds and created or loaded 6,854 host pipelines. Preview
10 makes both stages honor the used-only selection. The recorded lists would
queue 3,910 pipelines for packing with the corrected command.

The replays below loaded the packed library and the same copied save on the
Core Ultra 9 275HX and RTX 5070 Ti Laptop GPU. Both ran at native 2560?1440
upscaled to 3840?2160 with ray tracing, DLSS and frame generation off.
Both enabled the experimental buffer refresh settings `WINBOX_NEW_BATCH=1`,
`WINBOX_FUSED_REFRESH=1`, `WINBOX_MAP_ONCE=1`, `WINBOX_FAST_CORES=2` and
`WINBOX_ASK_FIRST=1`. Gameplay samples averaged at least 2,500 draws per
frame. The run with 12 refresh workers followed the run with eight.

| Refresh workers | Gameplay samples | Average rendered FPS | Lowest sample | Average at 5,000?7,000 draws per frame | Median submission preparation in that band | Minimum Windows commit headroom |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 8 | 122 | 19.77 | 2.04 | 21.29 | 31.05 ms | 513 MiB |
| 12 | 128 | 19.64 | 9.91 | 21.03 | 31.55 ms | 304 MiB |

Each run's detailed gameplay samples reported zero pipelines pending.
Preparation includes buffer copies, which took a median 16.95 and 17.45 ms
in that draw band. No gameplay sample reached 30 FPS. The runs establish
that preparation time and commit pressure can persist after preload.

The public build dropped the triangle-collection compute shader on the
32-lane GPU. Its console group uses all 8,192 shared dwords. The selected
wave32 lowering needed one extra dword for coordination, taking it past
the 32 KiB host limit.

An isolated translator build folded the 1,024 logical threads onto 512
host threads and created the host pipeline. A separate compute test with
1,024 logical threads and a full 32 KiB of shared memory ran on the GPU
and passed. All 21 compute output comparisons against Windows DXC passed
with shaders compiled by the local GDKX compiler.

The warmed replay averaged 19.41 rendered FPS across 126 gameplay samples
and reached 372 MiB of minimum sampled Windows commit headroom. The
pipeline was eligible for early warming. The replay showed pipeline
creation, with the title's dispatch and image output still unverified.

### Frame-pacing and DLSS candidate

A local candidate based on `db016c4a` presented a native 2560×1440 scene
at 3840×2160 using both the game's upscaler and DLSS Quality. The DLSS
dispatch reported the input and output sizes. Ray tracing and frame
generation were off in each run. All four used the same copied save on
the Core Ultra 9 275HX and RTX 5070 Ti Laptop GPU.

| Candidate run | Gameplay samples | Average rendered FPS | Lowest sample | Minimum Windows commit headroom |
| --- | ---: | ---: | ---: | ---: |
| Stock, cold shader cache | 60 | 12.79 | 0.09 | 334 MiB |
| DLSS Quality after the first run | 116 | 16.92 | 2.80 | 430 MiB |
| Stock after warming 650 pipelines, pacing on | 118 | 17.92 | 5.87 | 383 MiB |
| Stock with the same cache, pacing off | 124 | 19.37 | 5.05 | 294 MiB |

The cold stock run logged a 12.8-second frame. In the warmed runs, the
median of the one-second frame-time p95 samples at 5,000–7,000 draws per
frame was 54.6 ms with pacing on and 66.5 ms with pacing off. The draw band
contained 13 and 93 samples respectively. The pacing logs showed batches
where held presents waited another 11–18 ms on average. The runs progressed
through the save at different rates. The result leaves sustained 30 FPS
and stable memory unverified.

## Current laptop build

Starting the kernel write-watch query early (`WINBOX_ASK_FIRST=1`) averaged
7.20 rendered FPS over 70 loaded-scene samples at 1440p-to-4K. The control,
run second with the same executable, save and cache, averaged 4.24 FPS over
70 samples. From seconds 90 through 120, median submission-thread watch
time was 5.9 ms per frame with the option and 7.3 ms in the control. The
foreground query is repeated when a GPU copy-back completes during planning.
Minimum sampled Windows commit headroom was 512 MiB with the option and
302 MiB in the control. Window captures showed different camera positions in
the interior, so the image and aggregate FPS comparisons mix scene variation
with the scheduling change. VIctory-NVIDIA early query

In the reverse-order 540p ray-tracing comparison, the control averaged
9.93 rendered FPS over 59 loaded-scene samples. The enabled run averaged
17.59 FPS over 60 samples, with 29 at or above 20 FPS. From seconds 80
through 110 at 5,000 to 9,000 draws per frame, the means were 10.31 and
20.14 FPS over 28 and 29 samples, respectively. The runs used the same
executable and save, shared a cache and kept frame generation disabled.
The enabled run dipped to 0.20 FPS during loading, and its minimum sampled
Windows commit headroom was 4,436 MiB. Early write watch is opt-in.

The downloaded `v0.1.0-preview.2` executable reached the same save with
the 540p preset and early write watch enabled. It initialized all 53
builder pipelines, but averaged 3.07 rendered FPS across 35 loaded-scene
samples in the 100-second smoke test. The run spent much of that period
in loading and stalls, so the earlier 540p timing was not reproduced.

A repeat used the same downloaded executable and copied save after warming
2,000 previously used pipelines with four workers. All 2,000 compiled in
197 seconds. From seconds 50 through 80, the loaded-scene averages were
3.52 rendered FPS before warm-up and 3.57 FPS after it, each over 26 samples.
The last pipeline sample within 100 seconds reported 1,105 pending before
warm-up and 466 after it, with 1,178 and 12 dropped indirect calls,
respectively. The warmed run continued to 139 seconds. After second 105
it averaged 15.72 FPS across 31 loaded-scene samples and peaked at 19.96 FPS.
Minimum sampled Windows commit headroom was 2,348 MiB in that longer run.
The comparison includes changes in scene timing and driver cache state.

In two copied-save runs at 1440p-to-4K, `WINBOX_GUARD_BATCH=1` averaged
5.79 rendered FPS over 72 loaded-scene samples. The control averaged 7.86
FPS over 80 samples. In seconds 90 through 135 and the 5,000 to 9,000 draw
band, the averages were 5.83 and 8.11 FPS. The enabled run logged up to 15
guard batches per frame. Its median time spent preparing submissions in
that time window was 69.7 ms per frame, compared with 61.7 ms in the control.
Both used the same executable and shared cache, with the enabled run second.
The option stays off in the presets. The concurrent-write regression test
checks that the journal retains writes with one view and with three aliased
views. [foxhound mapped-view refresh change](https://github.com/readmet3xt-lab/foxhound/commit/dd8c48abbf65cc6f55308e87e524049d18bcbd52)

The current source build initialized all 53 builder pipelines in two
stock Series X runs with frame generation off. With a 1,536 MiB texture
reserve, 76 loaded-scene samples averaged 3.96 rendered FPS. The control
averaged 8.50 rendered FPS over 81 samples. The reserve stays off in the
presets. [Texture budget and commit measurements](windows-memory.md#texture-streaming-reserve)

The sprite and trail particle-lighting programs already use local 32-lane
waves on this laptop. Both validated and created D3D12 compute pipelines.
The upstream change makes the same wave-size choice in its folded translator.
The two programs still need an in-game lighting comparison.
VIctory-NVIDIA particle light atlas change

With the `v0.1.0-preview.1` source, the 540p profile averaged 16.81 rendered
FPS with `WINBOX_MAP_ONCE=1` and 13.96 FPS with it disabled. Seventeen of 68
loaded-scene samples reached 20 FPS with the option enabled. The control run
had 70 loaded-scene samples and peaked at 18.42 FPS. Both runs initialized
all 53 builder pipelines. Logged mapping time was higher in the enabled run,
and both runs stalled. Page-mapping batching remains opt-in.

The executable downloaded from the public preview initialized all 53
builder pipelines and presented at 3840×2160 with the Series X 2560×1440
scene profile. It averaged 2.57 rendered FPS across 54 loaded-scene samples
with frame generation off. The preview verifies the launch path and output
size on this laptop. Its sustained frame rate and visual parity remain open.

Warming 400 recorded pipelines with the downloaded executable took 45 seconds.
The repeat averaged 2.76 rendered FPS across 56 loaded-scene samples. The
final sampled pipeline backlog fell from 1,092 to 484, and Windows commit
headroom fell below 312 MiB in both runs.

The F1 **Series X Ray Tracing** preset uses a 2560×1440 scene, 3840×2160 output
and `WINBOX_RANGE_MEMO=1`. **Series S Ray Tracing** uses a 540p scene with
DLSS Performance, `WINBOX_NEW_BATCH=1`, `WINBOX_FUSED_REFRESH=1` and
`WINBOX_FAST_CORES=2`. Both enable the builder and disable the ambient lighting
substitutes and frame generation. Select **Save and Restart Now** to apply
either preset.

In paired 540p runs on November 30, worker-side checking raised the average
from 14.49 rendered FPS in 97 loaded-scene samples to 18.84 FPS in 96 samples.
Nine control samples and 57 worker samples reached 20 FPS. The highest worker
sample was 23.59 FPS and the lowest was 0.23 FPS. Both runs used the same
executable, copied save, 30 FPS cap and fast-core settings. Over seconds
80 to 135 and 5,000 to 7,000 draws per frame, the averages were 16.86 and
19.92 FPS across 53 samples each. Upstream worker refresh change

In paired 150-second copied-save runs on November 30, 2026, the stock Series X
profile averaged 8.84 rendered FPS across 85 loaded-scene samples with recurring
partial reads reused (0.22 to 13.44). With reuse disabled, it averaged 3.90 FPS
across 81 samples (0.23 to 12.71). Both runs used the same executable and
initialized all 53 builder pipelines. The runs count samples with at least
2,500 draws per frame. Scene timing varied between runs, and neither reached
20 FPS in those samples. The reuse path remembers exactly which part of a
buffer was read and checks the write journal before reusing it.
Upstream partial buffer refresh optimization

At 540p, batched refresh checks averaged 17.57 rendered FPS over 77 loaded-scene
samples, with 21 samples reaching 20 FPS and a peak of 21.70 FPS. The control
averaged 14.17 FPS over 74 samples. Combining batching with recurring-range
reuse averaged 13.71 FPS over 73 samples, so the Series S preset leaves
recurring-range reuse off.

An exploratory 540p run with `WINBOX_FAST_CORES=2` averaged 18.36 rendered
FPS over 78 loaded-scene samples and peaked at 22.50 FPS. Forty-five samples
reached 20 FPS. The later worker-check comparison used the same scheduling
in both runs.

After the particle shader update, two 180-second copied-save runs at 540p
used the same executable and `WINBOX_FAST_CORES=2`. The 22 FPS cap averaged
12.82 rendered FPS over 99 loaded-scene samples. The 30 FPS cap averaged
12.14 FPS over 118 samples. Both runs had stalls and the 30 FPS run reused
the shader cache warmed by the first run. The launcher keeps its 30 FPS cap.

### Earlier comparisons

The November 30 release initialized all 53 builder pipelines and presented
at 3840×2160. In a 150-second copied-save run, 73 samples with at least 2,500
draws per frame averaged 3.00 rendered FPS (0.19 to 3.58). Frame generation
was off. System commit reached 98% during the run. The median submission
preparation time in samples above 20 ms was 67.8 ms.

The same copied-save test with the Series S profile, a 540p scene and DLSS
Performance averaged 14.17 rendered FPS across 74 loaded-scene samples
(0.35 to 18.45 FPS). All 53 builder pipelines initialized. Frame generation
was off during this run as well.

VIctory-NVIDIA `e1251c31` was tested in a separate checkout with the Series
X picture and its experimental DXR 1.1 path. The first run averaged 0.25 FPS
in loaded-scene reports. The repeat averaged 0.19 FPS after warming 1,600
recorded pipelines, with hundreds of pipelines still being made during play.
The DXR manager initialized and built acceleration structures. These runs
did not establish steady-state DXR performance. Upstream hardware ray tracing

On November 30, 2026, a copied-save run on the RTX 5070 Ti Laptop initialized
all 53 builder pipelines and averaged 5.54 rendered FPS over a 95-second
gameplay window. `WINBOX_NEW_BATCH=1` skips unchanged refreshes with a shared
write-watch journal read. A comparable run averaged 5.61 FPS, while median
submission preparation rose from 78.3 ms to 82.5 ms. The Series X preset uses
the separate recurring-range optimization described above. The 20+ FPS and
Series X visual parity targets remain open.

In a later 95-second comparison, a cache for refused combined write-watch
probes avoided zero calls. The run's higher FPS gives no evidence for that
cache, so it was removed. With 1 MiB loose buffer windows and shortened root
windows (`WINBOX_WINDOW_KB=1024`, `WINBOX_WINDOW_TAILS=1`), the same release
averaged 3.88 FPS versus 5.39 FPS at default window sizes. Peak private memory
was about 28 GiB in both runs. Keep the default window sizes on this laptop.

Increasing the in-flight command-list cap from 256 to 384 averaged 5.13 FPS
in another 95-second run, with 461 MiB minimum system commit headroom.
The default-cap reference averaged 5.39 FPS and reached 452 MiB of headroom.
The scenes varied in draw count, and the higher cap showed no clear gain.

With ray tracing and limited host RAM, the build puts eligible ray-tracing arena
mirrors in pageable memory. `WINBOX_CARD_CPU_HEAP=0` disables this path for a
comparison. Play logs report the active adapter, launch profile, builder
pipeline count, memory pressure, and rendered FPS.

The November 25 measurements below describe earlier builds. At that stage the
builder restored indirect lighting in the dorm and added roughly 40 ms to the
GPU work per frame. `WINBOX_AMBIENT=1` supplies an estimated ambient light when
the builder is disabled.

## What the title does

The title's indirect light (probes, bounce, reflections) and the
shadows of its lamps and sun are ray traced. Without them, anything the sun
does not hit directly is black: interiors, the shadowed side of a face, rooms
lit only by lamps.

The title does not use a ray-tracing API:

- Traversal is ordinary compute-shader code: a per-thread stack in shared
  memory, and loads through raw 40-bit addresses of title memory.
- The static world's acceleration structures ship pre-built in the title's
  data, in the console GPU's native node format (64-byte nodes: box nodes with
  four children and 16-bit float bounds, 128-byte box nodes with 32-bit float
  bounds, triangle nodes, instance nodes). They are unpacked on the GPU.
- A set of builder programs (from the title's `XboxBvhBuilder.dll`, 52 compute
  programs) builds and refits the dynamic structures on the GPU every frame.
- Only the per-node test is hardware: the instructions
  `image_bvh64_intersect_ray` and `image_bvh_intersect_ray`. One call tests a
  ray against a box node's four children (returning the hit children, nearest
  first) or against a triangle node (returning the intersection's numerator,
  denominator and barycentric numerators).

So mapping this onto the host's own ray tracing (DXR) is not practical: the
layer would have to know the geometry behind structures the title never
describes to it, and the traversal loops live in 64 of the title's own
programs. This fork runs the title's builder and traversal as translated
shaders and emulates the one instruction.

## What this fork adds

1. **The builder programs translate** (all 52, with host pipelines on the RX
   7900 XTX; the title creates 53 such pipelines). They pass buffer addresses in a spilled parameter table
   rather than in descriptors. Added: the spilled user-data table, root
   unordered-access views (translator and host binding), byte and 16-bit buffer
   accesses, and several control-flow shapes.
2. **Title memory by raw address from shaders.** A directory with one entry per
   64 KiB of title address space leads a shader to the layer's host copy of
   that memory; loads, stores, atomic add/sub and float min/max go through it.
   Before a dispatch the host makes ready the memory its root views and root
   constants name.
3. **The ray test, emulated in DXIL.** Four slab tests and a sorting network
   for box nodes; a watertight ray/triangle test for triangle nodes; both forms
   of the instruction. A plain Rust reference lives in
   `crates/winbox-shader/src/bvh.rs`; tests run the emitted DXIL on the GPU
   over 311 ray/node cases and compare with the reference bit for bit.
4. **The trace and shading programs translate** (59 of 64 trace programs, and
   the irradiance-cache shading program). This needed lane masks treated as
   plain numbers on some paths, and exact forms for programs written for
   64-lane waves running on a GPU with 32-lane waves.
5. **A safety rule on the host side.** The builder's stages run only while
   every builder pipeline the title has created has a host pipeline; otherwise
   none run (`WINBOX_BVH_BUILDER=1` asks for it; `WINBOX_BVH_QUARANTINE=1`
   also keeps the builder's stores out of title memory, for a first test). A
   partly working builder wrote garbage bounds into title memory and crashed
   the title.

## The structures (from dumps of the arenas, `WINBOX_MEMORY_DUMP`)

- Header, 64 bytes: dword 0 the version 6 in the low half and marks in the high
  (0x8000 bottom level, 0x4 compacted, 0x2 rehydrated, 0x100 still packed),
  dword 1 the size in 64-byte nodes, 3 the number of elements, 4-9 the bounds,
  10 the offset of the box nodes, 12 the root's node pointer, 13 the offset of
  the elements, 14 the offset of the parent table (from the header; the static
  ones' index counts the leaves too, so it is negative).
- An instance is 128 bytes at the top level's offset 13: a 3x4 matrix in dwords
  0-11, id and mask, flags, the root pointer (bit 30 set for static ones), the
  bottom level's address in 256-byte units.
- The static world's structures are shipped **packed ("dehydrated")** and
  unpacked in place, once, by DecompressHeader, Box32/Box16Rehydration and
  LeafRehydration when they have been streamed in (3,000 in the opening).
- Dynamic ones are built, their compacted size read back by the title from a
  small buffer, and copied to a place of that size.

## How title memory by address is held (`memory.rs`)

Pages of 64 KiB in arenas on the card, whole title buffers in their own copies,
pages with small title buffers as windows of title memory. The module's
comment has the rules. In short: what the builder stores stays on the card
(only small title buffers it was given to write come back); a packed structure
goes up whole when the builder comes to it; title buffers take its stores only
after it was given them as an unordered access view.

| variable | does |
|---|---|
| `WINBOX_BVH_BUILDER=1` | the builder's stages run |
| `WINBOX_BVH_FENCES=0` | no fences around the builder's buffer atomics (beloooo's 72e748ea has them too) |
| `WINBOX_BVH_SIZES_WAIT=1` | submissions that ask for structures' sizes are waited for (off: no help, slow) |
| `WINBOX_BVH_BOUNDS=0` | the builder's accesses are not bounded |
| `WINBOX_BVH_TRACE=1` | logs what sizes are asked, when they came, and the copies (diagnostics) |
| `WINBOX_BVH_QUARANTINE=1` | nothing it stores comes back to title memory |
| `WINBOX_MEMORY_CARD_MB` | the most of it on the card (4096) |
| `WINBOX_MEMORY_DUMP=<folder>` | a file `go` there writes the arenas out (diagnostics) |
| `WINBOX_UPLOAD_LOW=0`, `WINBOX_LENT_HEAP=0` | lists' upload memory above 2^40, no view heap for lists without one, as before |

Every ten seconds the log has a line "title memory by address: ..." with pages,
dispatches, faults and what came.

## Known gaps

- Dynamic structures overlap each other (8 of 65 good in run light-10, 48 of
  275 in light-15). Part of the cause, run light-11's trace (`WINBOX_BVH_TRACE=1`): the title asks for a new
  structure's compacted size, reads it one or two frames later without looking
  whether it is there, takes memory of that size and has the structure copied
  into it. Our submissions land up to two frames late; the title read what the
  slot held before, another structure's size, and the copy wrote over the
  neighbours. Waiting for a submission that asks (`WINBOX_BVH_SIZES_WAIT=1`)
  did not mend it and costs some 20 ms a frame (light-15): the title asks in
  every frame, and what it read was as old as before. Open.
- What a structure that was written over says of its size sent the builder's
  copy of it through gigabytes of other structures; bounded now
  (`WINBOX_BVH_BOUNDS`). Pages touched that are not there: 2,500 a frame
  before, 90 after (the dorm).
- The card's time in the dorm with the builder (timing run light-13, title's
  commands 84 ms): `CopyForBVHUpdate` 13.3 ms in 63 dispatches (before the
  bound), traces 24 ms (`RaytraceVBuffer` 7.9, screen probes 6.4, irradiance
  cache 3.5, primary probes 2.3, shadows 1.6).
- Captures made on 2026-11-25 (builder on or off) hang the card in a replay
  (cause unknown; do not try).
- Five shadow-mask trace programs do not translate (a structure's address out
  of a descriptor picked from the heap by a computed index: the host would have
  to give a table of addresses by slot). The title did not create them in any
  run so far.
- The 540p runtime still drops `vfx_triangleClip:CS_CollectTriangles_Meshlets`
  (`6b82bc7d22016cb5`). Its 1,024-thread group needs more than 32 KiB of shared
  memory with wave32 lowering. The four model particle emitters now validate
  and create pipelines on the laptop. [foxhound particle shader fix](https://github.com/readmet3xt-lab/foxhound/commit/4ec928a61e2f4862891c48b3f24d670a8331af58)
- An access to a page that is not there is lost (a read gives zero, a store is
  dropped).
- Not publicly documented, and assumed: the instruction's rounding, the order
  of two boxes entered at the same distance, and the result for a ray exactly
  through an edge.

## Without rays: the stand-in (`crates/winbox-gpu/src/ambient.rs`)

Without structures every ray misses. The title's program that resolves the
diffuse light of its screen probes (`CS_ScreenProbes_TemporalResolve_*`, list
184 of a frame) then leaves the sky's light outdoors, nothing indoors, and in
blocks of tiles what the probes' memory held. `WINBOX_AMBIENT=<share>` raises
it to an estimate right after that program: the title keeps, for its own screen
traces, the light visible surfaces send out (`CS_CacheScreenSpaceRadiance`,
1280x720, the frame before); its mean in 64x36 cells is gathered at 160x90
points, each cell weighted by the share of the surroundings it covers, as a
directional value; each pixel takes it between the points by depth, with its
normal and a shade in creases. So level and tint follow the hour, the room and
its lamps. What the program left counts up to four times the estimate.

Where it can be put, and the crease shade, are beloooo's (WinBox-Belobug-AMD
06031237, 4f45ab88, cd9f78ce); `WINBOX_AMBIENT=constant:<level>` is that
fork's constant.

| variable | does |
|---|---|
| `WINBOX_AMBIENT=<share>` | the estimate, 1 all of it (unset: the title's own) |
| `WINBOX_AMBIENT=constant:<level>` | the same light everywhere |
| `WINBOX_AMBIENT_SHADE=<strength>,<metres>` | the creases (1,0.6) |
| `WINBOX_AMBIENT_AIR=<multiple>` | what the air scatters is bounded by a multiple of the light around (off: the brown veil in the day room stays with it, light-14) |

It is off while the builder runs.

## Hardware ray tracing (`WINBOX_HW_RT=1`)

When enabled via `WINBOX_HW_RT=1`, the F1 **Ray Tracing > Hardware** mode, or the
`series-x-rt` / `series-s-rt` presets, WinBox replaces the title's `XboxBvhBuilder.dll`
software compute builder with `crates/winbox-hle/src/modules/xboxbvh.rs` and
`crates/winbox-gpu/src/hwrt.rs` to build native DXR 1.1 BLAS/TLAS acceleration structures,
and `crates/winbox-shader/src/emit/rayquery.rs` lifts console traversal loops to inline
HLSL/DXIL `RayQuery` instructions (`SLOT_TLAS_BASE..=SLOT_TLAS_MAX`). Unlifted loops always
miss, `WINBOX_UNIFIED_BACK` / `WINBOX_WC_NO_BACK` stay disabled to avoid DXR flicker,
transient scratch/remap buffers use fence-safe `LeasePool` retention (`HostList::hold`),
TLAS remaps are ordered at submission (`HostList::at_submit`), BLAS memory is budgeted with
LRU eviction, and the decoded meshlet index cache is bounded at 256 MiB.

## Where to look

- `crates/winbox-shader/src/bvh.rs`: the reference for the node test.
- `crates/winbox-shader/src/emit/lower.rs`, `crates/winbox-shader/src/emit/rayquery.rs`: lowering of BVH node tests, memory by address (`Lower::memory`), and DXR 1.1 `RayQuery` lifting.
- `crates/winbox-shader/src/resource.rs`: address tracking for descriptors and raw addresses.
- `crates/winbox-gpu/src/hwrt.rs`, `dxr.rs`, `pipeline.rs`, `draw.rs`: DXR 1.1 BLAS/TLAS builds, compacted-size answers, builder rule, and host root/TLAS views.
- `crates/winbox-hle/src/modules/xboxbvh.rs`: `XboxBvhBuilder.dll` HLE exports.
