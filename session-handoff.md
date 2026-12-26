# FlareUp session handoff — 2026-12-26

## Branch and location

The writable checkout is in this workspace under `work/flareup`, based on the user's local `codex/linux-automation-engine-plan` commit `4fe8580`. The original checkout at `/home/steven/Code/flareup` is read-only in this session and still contains the user's original uncommitted work.

## Completed

Automation failure accounting and rollback, local-time scheduling, Snap/XDG desktop discovery, Jump Mode safe rendering, quick-toggle exit reporting, frontend lint repairs, PR CI workflow, and revised product roadmap are committed in the writable checkout. The matching tree is published on GitHub branch `codex/linux-automation-engine-plan` in draft PR #7. See `progress.md` for check results.

## Outstanding verification

Native `cargo test` could not run locally offline because `aho-corasick v1.1.3` is not cached. PR CI built the Node sidecar and Swift wrapper and passed 124 Rust tests; frontend CI passed 42 tests. Firefox was traced to `/var/lib/snapd/desktop/applications/firefox_firefox.desktop`; discovery code changed, but installed GUI launch has not been tested. Agy Neon's CLI was blocked by the sandbox's local socket restriction; no Agy review was obtained.

## Next steps

1. Run the manual GNOME Wayland smoke tests on the installed app before merging, including Snap Firefox.
2. Replace the launch command's whitespace split with correct `.desktop` `Exec` parsing and test quoted paths and field codes.
3. Upgrade or patch `wl-clipboard-rs 0.8.1` before lifting the Rust 1.99 CI pin.
4. Resolve whether `1.5.0` is the intended release version.
