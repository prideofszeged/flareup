# FlareUp build performance

Measured 2026-12-26 on GitHub-hosted Linux runners. All three experiments checked out [the same application revision](https://github.com/prideofszeged/flareup/commit/2407f69a8c7ba415b0c6c5d9de894c64834eb4e5). These are job durations from start to completion. Queue time is excluded. Frontend and native tests run concurrently. Debian packaging is separate from the normal pull request checks.

## What changed

| Job or step                            | Merge / first package | Repeat with Rust cache | Rust and Swift caches |
| -------------------------------------- | --------------------: | ---------------------: | --------------------: |
| Full frontend job                      |                1m 34s |                 1m 24s |                1m 40s |
| Formatting and ESLint                  |                   46s |                    38s |                   51s |
| Full native test job                   |                4m 20s |                 2m 09s |                1m 25s |
| Cargo test step, including compilation |                2m 10s |                    19s |                   14s |
| Full Debian job                        |                7m 55s |                 3m 34s |                3m 21s |
| Tauri build and bundle step            |                5m 43s |                 1m 40s |                1m 49s |
| Cargo release build inside Tauri       |                5m 14s |                 1m 12s |                1m 17s |

[Merge tests](https://github.com/prideofszeged/flareup/actions/runs/51987237389) · [Original package](https://github.com/prideofszeged/flareup/actions/runs/51987429792) · [First repeat](https://github.com/prideofszeged/flareup/actions/runs/51988780933) · [Second repeat](https://github.com/prideofszeged/flareup/actions/runs/51989127592) · [Benchmark workflow](https://github.com/prideofszeged/flareup/blob/892e77ccd7b14989be14337a5d187f97a7818541/.github/workflows/package-merged-flare.yml)

The merge and packaging runs missed their Rust caches. The repeats reused compiled dependencies and rebuilt FlareUp. The first package included a two-second artifact upload. The repeats did not upload another installer. The second repeat passed a fresh install and a same-version reinstall. All three installed packages reported `flare 1.5.0+g2407f69a`. Both repeats passed all 42 frontend and 124 Rust tests. All Debian jobs used the same development packaging settings with LTO off, 16 code generation units and optimization level 2. The regular size-optimized release profile and nightly AppImage were not timed.

Rust caching is already enabled in the standard CI workflow. A [previous warm PR](https://github.com/prideofszeged/flareup/actions/runs/51961642192) ran the native job in 2m 25s with a 20s Cargo test step. The merge job spent 129 seconds compiling and under a second running 124 tests. Removing tests would miss the bottleneck. One run per configuration is directional evidence. Runner load, cache transfer and package mirrors vary.

With a Rust cache hit in both experiments, the Swift setup and build steps fell from 36 seconds to a one-second restore of about 27 MB in the native job. The full job fell from 129 to 85 seconds. The slower of the two verification jobs then took 100 seconds. Parallel lint took 38s and 51s against a serial baseline of 46s. Keep the current lint path for now. The package job improved from 475s to 201s overall. Most of that difference was the already available Rust cache. Comparing just the two warm package runs gives a 13s improvement, with different runner times and one additional reinstall.

## Implementation on this branch

[Native setup](../.github/actions/native/action.yml) caches the unmodified Swift wrapper and matching runtime, checks their hashes and verifies dynamic links before Cargo runs. Its cache key includes the action recipe and the wrapper tree. Rust keeps separate caches for the `rust` and `deb` jobs. Serial frontend checks remain unchanged.

[Development packaging](../.github/workflows/deb.yml) runs on relevant pushes to main, PRs changing the packaging workflow or native setup, and manual dispatch once merged. It tests the checked-out commit on Ubuntu amd64 and retains a checksum and installer for 14 days. Branch and PR builds do not publish releases. See [GitHub releases](#github-releases) for the separate tag trigger. New commits cancel obsolete checks on the same PR.

## Rollout priorities

1. **Keep separate persistent caches for tests and packages.** Preserve the native job ID and existing Rust cache. Give the Debian job a stable ID and profile. Populate both from trusted default-branch builds. Retain lockfile and toolchain invalidation. Log exact hits separately from fallbacks. Do not attach a package build to every PR. Cancel superseded runs on the same PR, while leaving merge and packaging runs alone.
2. **Reuse the Swift wrapper and runtime.** Both jobs need the same wrapper. Cache its unpatched shared object and matching Linux runtime libraries. Key on OS image, architecture, Swift version, wrapper source, package manifest, vendor inputs and a recipe version. A miss installs Swift and builds the wrapper. On restore check required files and dynamic linkage, then stage copies so the Rust build script can patch them. Rebuild on an invalid cache. Keep release builds isolated from untrusted writes.
3. **Measure lint independently.** The experiment runs Prettier and ESLint concurrently after type checking and propagates either failure. Keep the same file coverage. Enable parallel execution only if repeat measurements show a consistent reduction without memory pressure. Leave the test suite intact.
4. **Improve the local edit cycle.** Use `just dev-frontend` for UI-only iteration and `just dev` for desktop behavior once native prerequisites are built. Evaluate the existing `just build-deb-fast` for install tests. Its `release-fast` profile inherits size optimization, while the measured Debian experiment used level 2. Verify the fast recipe prints the actual output path for its Cargo profile. Do not reuse an old file in `target/release`. Preserve the target directory between builds. Reserve a clean build for release verification, toolchain changes or an invalid cache.
5. **Fix nightly packaging separately.** The nightly job has its own WebKit version pins, Rust stable and a fixed Swift path. Align with the tested toolchains, then test an actual AppImage on a fresh runner. Keep the release profile unchanged until size, startup and memory are measured together.

## Rollout and verification

Use the benchmark workflow as a reference. Its checkout is intentionally fixed to the baseline. The normal PR workflow must check out the commit under review. Keep the build experiment isolated from publication.

- Run the same revision three times cold and three times warm. Record median and slowest job, cache transfer time and size, runner time, artifact size and installed CLI revision. Compare warm test jobs with a warm control.
- Change a Swift source, Rust lockfile and frontend component separately. Confirm each affected input rebuilds and unrelated caches survive. Make Prettier and ESLint fail separately on throwaway fixtures to verify both failures block the job.
- Require frontend checks, 42 frontend tests and 124 native tests at this revision, sidecar presence, an actual package install and same-version reinstall. Include new tests as they land. Verify the calculator, extension host and Firefox interactively before release.
- Target median warm verification below two minutes and a warm development Debian build below four minutes. Treat these as proposed budgets. Revert individual changes that add recurring failures or hide stale binaries.

## GitHub releases

For a stable Ubuntu amd64 release, align the version in package.json, src-tauri/tauri.conf.json, src-tauri/Cargo.toml and the FlareUp lockfile entry. Push a matching stable tag such as `v1.6.0` on the release commit. The DEB workflow checks the version, tests installation and focus, and passes its package to a separate publish job. That job verifies SHA256SUMS before creating the GitHub Release. Restrict release tag creation to trusted maintainers. Publishing a release makes its package eligible for installation.

Existing installations without the updater need a one-time manual upgrade. Download the Ubuntu package and SHA256SUMS from the same [FlareUp release](https://github.com/prideofszeged/flareup/releases), verify with `sha256sum --check SHA256SUMS` from the download directory, then open the verified .deb in Ubuntu's installer. Quit and reopen FlareUp.

On an updated installation, choose **Settings → About → Check for Updates**. FlareUp checks the latest stable GitHub Release only when requested. It accepts newer stable versions with a matching `flareup_VERSION_amd64.deb`. The installer rechecks the offer, size, GitHub asset digest and Debian metadata before asking Ubuntu for authorization through pkexec. The checksum protects against corruption and changed downloads. Trust in the publisher depends on the GitHub repository and release permissions. Choose **Restart FlareUp** after installation. This flow excludes CI artifacts, prereleases and AppImages.
