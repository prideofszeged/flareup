# Flare handoff — 2026-12-26

## Start here

[PR #7](https://github.com/prideofszeged/flareup/pull/7) is merged on `main` at `2407f69a`. The planning branch `codex/launcher-and-automation-plan` starts at that commit. Follow [the implementation plan](docs/LAUNCHER_AND_AUTOMATION_PLAN.md) and [the build investigation](docs/BUILD_PERFORMANCE.md). No new product features ship from this planning branch.

## Verified

- [Merge checks](https://github.com/prideofszeged/flareup/actions/runs/51987237389) passed 42 frontend and 124 Rust tests. Use the version pins in the workflow for native builds.
- [Debian packaging](https://github.com/prideofszeged/flareup/actions/runs/51987429792) checked out the exact merge. A clean Ubuntu amd64 runner extracted and installed `flare_1.5.0_amd64.deb` and reported `flare 1.5.0+g2407f69a`.
- The earlier installed launcher had no Firefox Snap entry in its cache. The desktop entry existed, GIO recognized it and the app was not hidden.

## Next session

1. Run `./init.sh` and confirm the installed build with `/usr/bin/flare --version`. The package version alone is ambiguous. Confirm the Cinnamon X11 hotkey, old-cache upgrade, Snap Firefox launch and profile retention. Record actual results. Repeat separately on GNOME Wayland.
2. Start `feat-005` with the old-cache regression fixture and desktop entry IDs. Keep product changes separate from CI improvements.
3. Compare the native dependency and Swift cache cases before adopting changes in the main workflow. Check the nightly AppImage job separately.
4. Resolve the public release number and the Rust clipboard dependency before broadening distribution or lifting the toolchain pin.

Preserve any uncommitted work in older clones. Keep machine-specific settings outside Git.
