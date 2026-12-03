# Source and attribution

WinBox is distributed under GPL-3.0-or-later. The source for each Windows release, including build and packaging scripts, is available at the matching tag. [Source tags](https://github.com/smacket-dev/WinBox/tags) ? [License](LICENSE)

The initial WinBox commit is a source snapshot assembled by `@smacket-dev`. Authors retain credit for their original contributions. Copyright and license notices in the source files and third-party notices apply to the components they cover.

## Contributors

- Project foundations and translation work ? `@Marvisak`, `@trustno1-coder`, `@TaynanGT`, `@fxceless`, `@readmet3xt-lab`, `@codec-d`, `@DexNom`, `@avatarmanz`, and other upstream contributors.
- Memory handling and read-beside work ? `@myokex` and Joshua Odom.
- Zero-length write-combined range cleanup adapted from `@hardly-relevant`, [ProjectLeonida/mandy#2795](https://github.com/ProjectLeonida/mandy/pull/2795), commit [`f85d1790a7d625ee79370d6a560b8eb2e67564ee`](https://github.com/ProjectLeonida/mandy/commit/f85d1790a7d625ee79370d6a560b8eb2e67564ee). WinBox uses its existing resolved allocation extent and does not adopt the optional write-back behavior.
- Hardware DXR 1.1 ? `@dyshay`, `@dakisback2`, and `@Leslie-d-a`.
- Additional contributions and testing ? `@Belobug`, `@ItsMK1`, `@mikan123pro`, and `@DueTonight`.

The console instruction decoder and portions of the runtime originated in XCL. [XCL source](https://github.com/xcl-dev/xcl) ? [Relicensing record](https://github.com/xcl-dev/xcl/issues/3002)

[BCPack third-party notices](docs/bcpack-third-party.md)
