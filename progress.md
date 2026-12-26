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
- PR #7 CI passed on GitHub commit `c465f9e`: frontend check, lint, and 42 tests; native Swift wrapper and Node sidecar builds; Rust formatting and 124 Rust tests (0 failed).
- Native CI uses Ubuntu 24.04 and Swift 6.1.2 to match the bundled SoulverCore module. Rust is pinned to 1.99.0 because the locked `wl-clipboard-rs 0.8.1` fails under Rust 1.100+. Upgrade or patch this dependency before lifting the pin.
- Local Rust tests could not run offline because the writable Cargo registry lacks `aho-corasick v1.1.3`; the fresh GitHub checkout provided the native verification. Manual Firefox launch and GNOME Wayland smoke tests have not run.

## Next gates

1. Smoke-test a fresh installed build on the user's GNOME Wayland session, especially Snap Firefox and automation trigger lifecycle.
2. Parse `.desktop` `Exec` quoting and field codes, test real entries, and reconcile the intended version (`1.5.0` in source vs `0.1.4` on main) before a release.
3. Agy Neon review remains pending because the local CLI cannot start under this sandbox's socket restrictions; an independent source review informed the roadmap.
