# WinBox development

## Keep public information current

Review `site/`, `README.md`, and the relevant docs before merging changes that affect public claims, setup instructions, hardware support, graphics features or defaults, compatibility milestones, benchmarks, known issues, or releases. Update affected material in the same change. Base claims on verified WinBox results, with the tested build and configuration identified.

- Keep the progress headline, verified milestones, count, percentage, and bar value consistent.
- When reporting benchmarks, include the GPU model and VRAM, CPU model, RAM, settings, and the measured workload. Label generated-frame and rendered-frame results explicitly.
- Use a green check and text for supported hardware, a red × and text for unsupported hardware, and a neutral label for unverified hardware. Scope evidence to the tested model and build.
- Once a public-facing change merges to `main`, check that the GitHub Pages workflow succeeds and confirm the updated content and source revision on the live site. For release changes, also verify the download link and the stable or prerelease label.

## Integrate upstream changes

Check relevant upstream work before writing a new fix. Integrate applicable fixes and features in focused changes, preserve original authorship and required notices, and credit contributors in `SOURCE.md` or the relevant documentation. Verify each integration against the current WinBox baseline before merging. Keep the working implementation when a candidate regresses, and record the failing case.
