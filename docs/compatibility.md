# Compatibility status

The latest verified milestone is the **opening 3D scene** for one supported Xbox Series executable. WinBox reached that checkpoint with the Series S 540p and Series X Ray Tracing presets on the tested NVIDIA configuration. The hardware table records the checkpoint and configuration for each tested build.

## Hardware compatibility

WinBox requires an x64 CPU with AVX2 and a Direct3D 12 GPU and driver with Shader Model 6.6 and directly indexed descriptor heaps. The hardware ray-tracing presets require DXR 1.1.

A hardware result applies to the tested WinBox executable, GPU, OS, driver, graphics settings, and observed checkpoint. Use a title run on that build to substantiate any gameplay claim. Upstream results, feature probes, synthetic tests, and code workarounds can guide what to test next.

| GPU brand or requirement | Status | Evidence |
| --- | --- | --- |
| NVIDIA RTX 5070 Ti Laptop GPU | ✅ Supported | The opening 3D scene was captured with the Series S 540p and Series X Ray Tracing presets on the tested configuration. See [build verification](#winbox-build-verification). |
| AMD | ◯ Unverified | [Historical diagnostic runs](findings.md#what-was-learned-on-the-rx-7900-xtx-2026-11-23-to-2026-11-25) list no traceable WinBox build. A WinBox title run is still needed. |
| Intel | ◯ Unverified | A WinBox title run is still needed. |
| Hardware below minimum requirements | ❌ Unsupported | WinBox requires an x64 CPU with AVX2 and a GPU and driver with Direct3D 12, Shader Model 6.6, and directly indexed descriptor heaps. Hardware ray tracing also requires DXR 1.1. |

### WinBox build verification

The clean `dae3875` Windows release executable (`cargo build --release --locked -p winbox`) started the registered Xbox Series master title on the RTX 5070 Ti Laptop GPU with Windows 11 build 26300 and NVIDIA driver 621.24. It aborted before the first frame when GameInput copied a six-byte device prefix into a seven-byte slice. Executable SHA-256 `fd9a843a27c973b910158ec386133ad503237625fc6c071e417dc21d7acabf4d`.

The Series X Ray Tracing tests of WinBox `d35a424` used the registered Xbox Series master, Windows 11 build 26300, the system Direct3D 12 runtime, and NVIDIA driver 621.24 on an RTX 5070 Ti Laptop GPU (12 GB), Core Ultra 9 275HX, and 32 GB RAM. It started from a copied opening save with Series X Ray Tracing, native 1440p rendered to 4K via DLSS Quality, hardware DXR 1.1, and frame generation off. The first-present controller tape sent one menu selection. Executable SHA-256 `d264d323ca31593f6149e60dc9133d26500270d850e25caf773420a972235fd5`.

Both runs logged first presentation and DXR 1.1 initialization. The cold run also captured visible startup artwork. The first started with an empty shader cache. The retry reused only the cache produced by the same WinBox binary and restored the opening save. Captures after the transition showed a black picture in both runs, while frame telemetry recorded 3D draws. The harness stopped the processes after the 160-second and 150-second timeouts and their shutdown grace periods.

The Series S 540p replay used the same `d35a424` executable, title, system, and driver. It restored the opening save and reused the shader cache from the earlier run of that executable. The resolved settings were 540p rendering, 1920×1080 output via DLSS Performance, ray tracing off, and frame generation off. A window capture about 126 seconds after launch showed the opening 3D scene, including the waterfront house. The harness stopped the process after the 175-second timeout and shutdown grace period. In-game control and sustained 30 FPS remain unverified.

WinBox `303b4c1` and the output-window shutdown build both rendered the opening room on the same GPU with the Series X Ray Tracing preset. The shutdown build's window capture shows dark square patches on the wall. A matched console image is still needed for a parity comparison. [Build and replay results](bug-journal.md#2026-12-03-output-window-shutdown)

## Milestones

| Milestone | Status | Evidence required or observed |
| --- | --- | --- |
| Title starts | Verified | The recorded title run loaded its executable and began executing title code. |
| First frame presents | Verified | The launcher recorded the title's first presentation and used it to start the input replay. |
| Menu responds | Verified | One recorded controller selection advanced the main menu. |
| Opening 3D scene | Verified | The opening scene rendered after the menu input, and diagnostics captured frames from it. |
| In-game control | Next check | Demonstrate responsive character movement and show the title's HUD or open and close its pause menu. |
| Checkpoint and reload | Pending | Complete a gameplay objective or reach a new checkpoint, then verify that the saved progress loads again. |
| Full playthrough | Pending | Reach the end credits with working progression and record any known blocking issues. |

The [controller replay notes](replay.md#timing-a-controller-replay) describe the input and launch sequence. The [capture journal](bug-journal.md#2026-12-02-indirect-drop-telemetry-and-full-resolution-captures) records opening-scene frames. A run that crosses several checkpoints verifies each checkpoint it demonstrably passed.

## Quality and performance

**Opening replay benchmark system**

| GPU | VRAM | CPU | RAM |
| --- | --- | --- | --- |
| NVIDIA GeForce RTX 5070 Ti Laptop GPU | 12 GB | Intel Core Ultra 9 275HX | 32 GB |

| Area | Current evidence |
| --- | --- |
| Frame timing | The 165-second Series X Ray Tracing replay of WinBox `22e3627` averaged **13.21 rendered FPS** over 1,251 heavy frames. Median frame time was **67.1 ms**, p95 was **136.0 ms**, and p99 was **223.2 ms**. All heavy frames exceeded the **33.3 ms** budget. |
| Rendering | The opening scene is visible. The Series X Ray Tracing capture shows dark wall artifacts, and a matched console visual comparison remains open. |
| Stability | The `22e3627` replay exited with code 0 after a close request. Minimum sampled Windows commit headroom was 314 MiB. A replay of the published preview crashed in NVIDIA's shader compiler during low commit headroom. Long-session stability is unverified. [Preview failure evidence](bug-journal.md#2026-12-03-preview-stability-and-list-workers) |
| Build coverage | Evidence covers one supported executable build. Synthetic tests exercise shared APIs and do not establish another title's compatibility. |

[Benchmark setup and full measurements](bug-journal.md#2026-12-04-series-x-ray-tracing-baseline)

When reporting a result, record the WinBox release tag or exact source revision, WinBox executable SHA-256, title build identity, OS build, graphics runtime, GPU model and driver, VRAM, CPU model, RAM, and resolved settings. Include the test duration, input, last observed checkpoint, rendering or stability issues, and a supporting log or replay. Report the same test conditions when comparing revisions.
