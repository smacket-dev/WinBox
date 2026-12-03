# Compatibility status

The latest verified milestone is **opening 3D scene** for one supported Xbox Series executable build. Four of the seven milestones below are verified for that build. The count measures observed checkpoints. Performance, rendering accuracy, stability, and support for other builds have their own evidence.

## Hardware compatibility

WinBox requires an x64 CPU with AVX2 and a Direct3D 12 GPU and driver with Shader Model 6.6. The hardware ray-tracing presets require DXR 1.1. GPU compatibility is tracked by model, driver, and observed milestone.

| Hardware | Status | Evidence |
| --- | --- | --- |
| NVIDIA GeForce RTX 5070 Ti Laptop GPU | ✅ Supported | Verified through the opening 3D scene on the benchmark system below. |
| AMD Radeon RX 7900 XTX | ✅ Tested | [Earlier gameplay runs](findings.md#what-was-learned-on-the-rx-7900-xtx-2026-11-23-to-2026-11-25) reached the prologue and first boat mission. |
| Intel Arc B580 | ◯ Unverified | WinBox includes an [Intel mesh-shader workaround](../crates/winbox-gpu/src/mesh_rest.rs). Current-build gameplay needs verification. |
| GPUs without Shader Model 6.6 | ❌ Unsupported | WinBox needs Shader Model 6.6 to run translated graphics shaders. |
| CPUs without AVX2 | ❌ Unsupported | The x64 host CPU must support AVX2. |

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
| Frame timing | The 118-second opening replay at native 1440p, 4K DLSS Quality, and hardware ray tracing averaged **10.8 FPS** across 671 heavy frames, with a median frame time of **86.8 ms** and a 95th percentile of **131.5 ms**. Sustained 30 FPS needs frames near **33.3 ms**. |
| Rendering | The opening scene is visible. Incorrect dark surfaces were reproduced, and a matched console visual comparison remains open. |
| Stability | Short matched opening runs completed without device removal or out-of-memory errors. Longer sessions are still unverified. |
| Build coverage | Evidence covers one supported executable build. Synthetic tests exercise shared APIs and do not establish another title's compatibility. |

[Benchmark setup and full measurements](bug-journal.md#2026-12-02-trunk-baseline-and-runtime-bcpack-tables)

When reporting a result, include the WinBox revision, executable build identity, GPU model and driver, VRAM, CPU model, RAM, render and output resolutions, preset, and what input or checkpoint was observed. Report the same test conditions when comparing revisions.
