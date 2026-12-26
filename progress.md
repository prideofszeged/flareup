# Session progress — 2026-12-26

## Objective

Preserve local FlareUp work, stabilize the launcher and automations, publish a review branch, and reprioritize the roadmap.

## Published work

- Recreated the branch and the original checkout's working changes in `work/flareup`. The original `/home/steven/Code/flareup` checkout remains untouched and dirty; local agent settings were excluded.
- Committed automation failure accounting and trigger rollback, local-time schedules, XDG/Snap/Flatpak discovery, palette launch errors, quick-toggle exit reporting, safe Jump Mode filename rendering, frontend lint fixes, and PR checks.
- Published the same Git tree to GitHub branch `codex/linux-automation-engine-plan` and opened draft PR #7. GitHub connector commits have different SHAs from the local Git commits, but matching tree SHAs were verified.
- Reviewed the old parity-based roadmap and updated `ROADMAP.md` with measured release gates, correct `.desktop` `Exec` parsing, automation preview, Linux event templates, starter workflows, and deferred work.

## Verification

- Local `pnpm check` passed with 0 errors and warnings; `pnpm lint` passed; 42 frontend tests passed; `cargo fmt --all --check` passed.
- PR frontend CI passed on the first two runs. Native CI first failed because the package's relative `-I` module path resolved from `src-tauri` on GitHub's runner; after correcting that path, CI exposed a Swift version mismatch (runner 6.4.3 vs bundled SoulverCore module 6.1.2).
- Updated `Package.swift` to derive bundled paths from its manifest location. `swift package dump-package` shows the intended paths. A clean local Swift release build passed from the package directory and with `--package-path` from `src-tauri`. The workflow now installs Swift 6.1.2, copies its own runtime libraries, and pins the native job to Ubuntu 24.04 because `setup-swift@v2` does not support the current Ubuntu 26.04 `ubuntu-latest` runner. This change still needs a fresh CI result.
- Local Rust tests remain unverified: the writable offline Cargo registry lacks `aho-corasick v1.1.3`. Manual Firefox launch and GNOME Wayland smoke tests have not run.
- Native CI subsequently reached Cargo and failed in locked `wl-clipboard-rs 0.8.1` under Rust 1.101. Rust 1.100 changed never-type fallback for older editions, which breaks this crate's inferred `collect()` type. CI now pins Rust 1.99.0 pending a dependency upgrade and a fresh test result.
- With Rust 1.99, CI compiled dependencies but Tauri's build script required `binaries/app-x86_64-unknown-linux-gnu`, which a fresh checkout lacks. The native job now installs workspace Node dependencies and builds the actual Node sidecar before `cargo test`. This step still needs CI verification; local sidecar build was unavailable because the sidecar workspace dependencies were not installed in this restricted checkout.

## Next gates

1. Publish the Swift manifest and roadmap correction, then inspect native CI and fix any further compile failures.
2. Smoke-test a fresh installed build on the user's GNOME Wayland session, especially Snap Firefox and automation trigger lifecycle.
3. Parse `.desktop` `Exec` quoting and field codes, test real entries, and reconcile the intended version (`1.5.0` in source vs `0.1.4` on main) before a release.
4. Update stale `TODO.md` verification claims after native tests pass. Agy Neon review remains pending because the local CLI cannot start under this sandbox's socket restrictions; an independent source review informed the roadmap.
