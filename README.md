<h1 align="center">
  <img align="middle" src="site/winbox.png" alt="" width="64" height="64">
  &nbsp;WinBox
</h1>

WinBox is a Windows x64 compatibility layer for supported Xbox Series executables. It translates D3D12.X graphics work, Xbox GDK memory/system APIs, and Scarlett RDNA2 shaders onto native Windows Direct3D 12 with optional NVIDIA DLSS upscaling, AMD FSR 3 frame generation, and DXR 1.1 hardware ray tracing. Supply your own legally obtained title files. WinBox releases contain the compatibility layer and documentation. [Project website](https://smacket-dev.github.io/WinBox/) · [Windows downloads](https://github.com/smacket-dev/WinBox/releases) · [Source and attribution](SOURCE.md)

## Quick start

1. If a WinBox Windows x64 ZIP is available on GitHub Releases, download it and extract `winbox.exe`. You can also build `target\release\winbox.exe` from source.
2. Place `winbox.exe` in your game folder beside the supported title executable (outside the repository).
3. Supply your BCPack format tables at runtime. Set `WINBOX_BCPACK_TABLES` to the file path or place `bcpack-tables.bin` in `%LOCALAPPDATA%\winbox` (or in `WINBOX_HOME` if set).
4. Optional: run `winbox.exe get-dlss` in the game folder to fetch NVIDIA Streamline/DLSS DLLs (`get-fsr` fetches AMD FSR 3; `get-d3d12` fetches the D3D12 Agility SDK). If Windows reports missing `VCRUNTIME140.dll`, install the x64 Microsoft Visual C++ Redistributable.
5. Run `winbox.exe play "C:\Path\To\Title.exe"`, replacing the example with the path to your executable. Press **F1** in-game to pick a preset or toggle **Ray Tracing** (`Off` / `Software` / `Hardware`), then choose **Save and Restart Now**. Press **F3** to toggle the live stats overlay.

[Asset policy](docs/asset-policy.md) · [NVIDIA DLSS setup](docs/dlss.md) · [Architecture](docs/architecture.md) · [Microsoft Redistributable](https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist)

### Upgrading an existing install

WinBox uses the `WINBOX_` prefix, `winbox.toml`, and `%LOCALAPPDATA%\winbox`.
The launcher accepts the previous environment prefix when a corresponding
WinBox variable is unset. It can still read the previous config, menu preferences,
and default BCPack tables. Existing saves remain usable in their original
directory if WinBox has no default save directory yet. Set `WINBOX_DATA_DIR`
to choose a different save location.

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

The workspace ships synthetic GPU, GDKX shader-compiler differential, HLE, loader, formats, CLI, and multi-tier end-to-end tests (`e2e_tier1`–`e2e_tier4`). For prior gameplay capture runs on the RTX 5070 Ti Laptop GPU baseline, see [docs/fork-ray-tracing.md](docs/fork-ray-tracing.md) and [docs/windows-memory.md](docs/windows-memory.md). Re-measuring full gameplay FPS and image parity on hardware against an Xbox Series X remains tracked alongside ongoing capture sessions.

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
cargo test --workspace --locked -- --test-threads 1
cargo build --release --locked -p winbox
.\scripts\package-release.ps1 -Version v0.1.0
```

For Scarlett GDKX shader differential hardware tests, point `WINBOX_CONSOLE_DXC` at `dxc.exe` under your GDKX installation, set `WINBOX_WARP=0`, and run `cargo test --release --locked -p winbox-shader --features host --lib emit::diff_tests -- --test-threads 1`.

The Windows workflow builds annotated version tags and saves the ZIP and SHA-256 checksum as a workflow artifact. The repository owner publishes both files from their GitHub account. Use `vMAJOR.MINOR.PATCH-preview.N` for prereleases and `vMAJOR.MINOR.PATCH` for stable releases. [Release workflow](.github/workflows/release.yml)

## Credits and license

WinBox incorporates open-source contributions. The source files preserve the original copyright and license notices. See [source and contributor credits](SOURCE.md) for attribution. NVIDIA Streamline, DLSS, and Reflex are NVIDIA technologies loaded dynamically at runtime.

WinBox is licensed under GPL-3.0-or-later. [License](LICENSE)
