<h1>
  <img src="docs/assets/winbox-banner.svg" alt="WinBox" width="100%">
</h1>

WinBox is an experimental compatibility layer for running supported Xbox Series executables on Windows x64. It translates console graphics and system calls into Windows equivalents. Support is specific to the executable builds listed in the [build registry](crates/winbox-game/src/lib.rs).

[Project site](https://smacket-dev.github.io/WinBox/) ? [Compatibility status](docs/compatibility.md) ? [Releases](https://github.com/smacket-dev/WinBox/releases) ? [Source and credits](SOURCE.md)

**Verified replay milestone: opening 3D scene.** WinBox reached the opening scene on the tested NVIDIA configuration using the Series S 540p and Series X Ray Tracing presets. The next check is live character movement and a working in-game HUD or pause menu. [Evidence and verification criteria](docs/compatibility.md)

> **WinBox does not endorse or participate in piracy.** Use files from a legally acquired copy of a game that you are authorized to use. This repository and its official releases provide WinBox and its documentation. The project does not host game files or link to unauthorized copies. [Asset policy](docs/asset-policy.md)

## Quick start

The tested configuration uses Windows 11 x64. WinBox requires an x64 CPU with AVX2 and a Direct3D 12 GPU and driver that support Shader Model 6.6 and directly indexed descriptor heaps. Hardware below these minimums is unsupported. Hardware ray tracing also requires DXR 1.1. Gameplay on Windows 10 still needs verification on a WinBox build. WinBox uses your own legally obtained title executable and files. BCPack texture decoding also requires a locally supplied format table.

**GPU compatibility:** The opening 3D scene has been captured on the RTX 5070 Ti Laptop GPU. The Series X Ray Tracing capture shows dark wall artifacts. Sustained 30 rendered FPS and visual parity still need verification. AMD and Intel still need verified WinBox gameplay results. [Builds, settings, and results](docs/compatibility.md#hardware-compatibility)

1. Get the Windows ZIP from [Releases](https://github.com/smacket-dev/WinBox/releases) when available, or [build WinBox from source](#build-verify--package). Put `winbox.exe` beside the supported title executable outside the source checkout.
2. Put `bcpack-tables.bin` in `%LOCALAPPDATA%\winbox` or set `WINBOX_BCPACK_TABLES` to the full file path.
3. Open PowerShell in that folder and run `.\winbox.exe play "C:\Path\To\Title.exe"` with your actual executable path.
4. Press **F1** for graphics settings and **F3** for the performance overlay. Use **Save and Restart Now** to apply changes that need a restart.

Optional commands fetch graphics runtimes separately. Use `winbox.exe get-dlss` for NVIDIA DLSS, `winbox.exe get-fsr` for AMD FSR 3 frame generation, and `winbox.exe get-d3d12` for the Direct3D 12 Agility SDK. If Windows reports a missing `VCRUNTIME140.dll`, install the [Microsoft x64 Visual C++ Redistributable](https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist).

[Asset policy](docs/asset-policy.md) ? [DLSS setup](docs/dlss.md) ? [Architecture](docs/architecture.md)

### Upgrading an existing install

WinBox uses the `WINBOX_` prefix, `winbox.toml`, and `%LOCALAPPDATA%\winbox`. Existing preferences can be read on upgrade. To point WinBox at a specific save directory, set `WINBOX_DATA_DIR`.

## F1 graphics presets

| Graphics Preset | Configuration |
| --- | --- |
| Series X Stock | Native 2560×1440 scene upscaled to 3840×2160 by the game, DLSS off, frame generation off, ray tracing off |
| Series S 540p | 540p scene, 1440p output, DLSS Performance, 30 FPS cap, frame generation off, ray tracing off |
| Series S No Frame Gen | 720p scene, 1440p output, DLSS Quality, frame generation off, ray tracing off |
| Series S Quality | 720p scene, 1440p output, DLSS Quality, requests 4× frame generation, ray tracing off |
| Series S Performance | 540p scene, 1440p output, DLSS Performance, requests 4× frame generation, ray tracing off |
| Series X Balanced | 1080p scene to 1440p output, DLSS Balanced, requests 4× frame generation, ray tracing off |
| Series X Quality | 1440p native rendered scene (`2560×1440`) upscaled to 4K (`3840×2160`) via DLSS Quality, 30 FPS cap, frame generation off, ray tracing off |
| Series S Ray Tracing | 540p scene, 1440p output, DLSS Performance, DXR 1.1 hardware ray tracing (`WINBOX_HW_RT=1`), 30 FPS cap, frame generation off |
| Series X Ray Tracing | 1440p native rendered scene (`2560×1440`) upscaled to 4K (`3840×2160`) via DLSS Quality, DXR 1.1 hardware ray tracing (`WINBOX_HW_RT=1`), 30 FPS cap, frame generation off |

Run `winbox.exe play --show-settings` to inspect resolved launch settings, active ray-tracing mode, and VRAM tier guidance before starting the executable. Without DLSS runtime files installed, Series S presets fall back to the 720p game upscaler.

## Capabilities & architecture

- **Memory & residency (`winbox-hle`, `winbox-gpu`)**: `XMemVirtualAlloc` reserves 40-bit console ranges by default and constrains `MEM_COMMIT == 0` + `ADDRESS_32BIT` allocations below 4 GiB with placeholder tracking, while upload-cache reclamation (`WINBOX_TEXTURE_KEEP_FREE_MB=512`), GPU-busy slot guards, and BCPack decoding (`winbox-formats`) bound commit and VRAM usage. [Memory details](docs/windows-memory.md)
- **Frame pacing & 1440p→4K scaling (`apps/winbox`)**: Title frame-rate patching enforces 30 FPS pacing (`33,333 µs`), `native_1440p` patches the Series X native scene (`2560×1440`), and Streamline DLSS Quality upscales `2560×1440` cleanly to `3840×2160` 4K with resolution-scaled F1/F3 HUD overlays.
- **Shader translation & Wave32 fixes (`winbox-shader`, `winbox-gpu`)**: Scarlett RDNA2 shaders translate to SM 6.6 DXIL with 4-byte SMEM address-component alignment, D16 `image_store` integer/signed typed views (`SLOT_STRIDES`), `OMSetSampleMaskX` (`0x470`) pixel sample masks, oversized mesh-shader signature linking, and persistent shader caching.
- **Hardware ray tracing (`winbox-gpu::hwrt`, `winbox-hle::xboxbvh`, `winbox-shader::rayquery`)**: `WINBOX_HW_RT=1` (or F1 **Ray Tracing > Hardware**) replaces `XboxBvhBuilder.dll` with host DXR 1.1 BLAS/TLAS construction, submission-ordered TLAS remap tables, fence-safe scratch lease pooling, 256 MiB bounded meshlet index cache, LRU BLAS memory budgeting, and inline `RayQuery` traversal lifting. [Ray tracing notes](docs/fork-ray-tracing.md)

## Verification & measurements

Synthetic tests cover the loader, system APIs, shader translation, and graphics behavior. Recorded title runs establish gameplay milestones for a specific build and settings. See [compatibility evidence](docs/compatibility.md) for what those runs verified, and the [benchmark journal](docs/bug-journal.md) for frame-time measurements.

The Series X Ray Tracing replay on the output-window shutdown build averaged **12.09 rendered FPS** across 1,350 heavy frames on an **NVIDIA GeForce RTX 5070 Ti Laptop GPU**, **12 GB VRAM**, an **Intel Core Ultra 9 275HX**, and **32 GB RAM**. [Benchmark settings and results](docs/bug-journal.md#2026-12-03-output-window-shutdown)

The Windows preview later reproduced an NVIDIA shader compiler crash on the same system when Windows commit headroom fell below 100 MiB. [Preview replay and failure evidence](docs/bug-journal.md#2026-12-03-preview-stability-and-list-workers)

## CLI commands & local files

| Command | Purpose |
| --- | --- |
| `winbox.exe` | Launches with saved F1 settings (`play` default) |
| `winbox.exe play --show-settings` | Prints resolved console, resolution, DLSS, ray-tracing, and VRAM tier profile |
| `winbox.exe preload --used` | Warms and packs pipelines recorded from previous runs |
| `winbox.exe get-dlss` / `get-fsr` / `get-d3d12` | Fetches optional NVIDIA Streamline/DLSS, AMD FSR 3, or D3D12 Agility SDK binaries |
| `winbox.exe upscaler-check [--output 3840x2160]` | Verifies host upscaler resolution targets and Streamline/FidelityFX readiness |
| `winbox.exe inspect` / `census` / `lib-exports` | Inspects PE images, DLL imports, and COFF import archives |
| `winbox.exe shader-info` / `translate` / `shaders` | Inspects and pre-translates shader containers |

| Local data | Default folder |
| --- | --- |
| Settings & key bindings | `%LOCALAPPDATA%\winbox` |
| Logs | `%LOCALAPPDATA%\winbox\logs` |
| Shader & pipeline caches | `%LOCALAPPDATA%\winbox\cache` |
| Saves | `%LOCALAPPDATA%\winbox\data` |

For crash reports, include `play --show-settings` output and the end of the corresponding file under `%LOCALAPPDATA%\winbox\logs`. [Replay tools](docs/replay.md) · [Linux & Proton notes](docs/linux-proton.md)

## Build, verify & package

Requires Rust (`rust-toolchain.toml`), Visual Studio C++ Build Tools, and the Windows SDK. `apps/winbox` embeds `site/winbox.ico` into `target\release\winbox.exe`.

```powershell
cargo xtask policy
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo build --release --locked -p winbox
cargo test --workspace --locked -- --test-threads 1 --skip oracle64::legacy_mul_forms_are_exact
.\scripts\package-release.ps1 -Version v0.1.0
```

For Scarlett GDKX shader differential hardware tests, point `WINBOX_CONSOLE_DXC` at `dxc.exe` under your GDKX installation, set `WINBOX_WARP=0`, and run `cargo test --release --locked -p winbox-shader --features host --lib emit::diff_tests -- --test-threads 1`.

The Windows workflow builds annotated version tags and saves the ZIP and SHA-256 checksum as a workflow artifact. The repository owner publishes both files from their GitHub account. Use `vMAJOR.MINOR.PATCH-preview.N` for prereleases and `vMAJOR.MINOR.PATCH` for stable releases. [Release workflow](.github/workflows/release.yml)

## Credits and license

WinBox incorporates open-source contributions. The source files preserve the original copyright and license notices. See [source and contributor credits](SOURCE.md) for attribution. NVIDIA Streamline, DLSS, and Reflex are NVIDIA technologies loaded dynamically at runtime.

WinBox is licensed under GPL-3.0-or-later. [License](LICENSE)
