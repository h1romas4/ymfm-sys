# Changelog

## [Unreleased]

- [ ] Support the `wasm32-wasip2` (Component Model) target.

## [0.7.0]

- Update ymfm to `de0929f`, including FM, ADPCM-B, YMF278B, OPM, YM2164, OPL, and OPLL accuracy fixes, plus CSM, envelope, timer, and saved-state fixes.
- Expose the YM2420 (OPLL2) variant.
- Saved states from earlier ymfm versions may not be compatible: Y8950, YM2164, and YM2610/YM2610B state layouts and OPN SSG-EG state semantics changed.
- Add opt-in host scheduling for delayed OPM mode-register writes.
- Expose YM2608 and Y8950 ADPCM-B ROM/RAM selection to external memory handlers.

## [0.6.0]

- Bundle an experimental atomics-enabled Wasm sysroot and select it automatically when atomics are enabled.
- Publish standard and atomics sysroot archives as release assets.

## [0.5.0]

- Update ymfm to `7c14828`, including YM2413 envelope accuracy fixes and a Clang warning fix.
- Require a C++17-compatible compiler for the updated ymfm source.

## [0.4.0]

- Update ymfm to `3057ed7`, including YM2612, YM2413, ADPCM, and state-saving fixes.

## [0.3.0]

- Support `wasm32-unknown-unknown` with a bundled libc++ sysroot and runtime.
- Add cross-platform Wasm CI and an `externref` example.

## [0.2.0] - 2026-08-15

- CI: expand cross-platform and `wasm32-wasip1` build verification, including version-tag and manual workflow runs.
- Docs: update README and rustdoc with clearer build, badge, and usage instructions.
- Packaging: stop tracking `Cargo.lock` so dependency resolution follows library users' projects.

## [0.1.0] - 2026-08-12

Initial release.
