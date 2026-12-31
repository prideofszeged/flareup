# FlareUp roadmap

Updated 2026-12-26 · [Implementation plan](docs/LAUNCHER_AND_AUTOMATION_PLAN.md) · [Build measurements](docs/BUILD_PERFORMANCE.md) · [Feature tracker](feature_list.json)

## Current baseline

[PR #7](https://github.com/prideofszeged/flareup/pull/7) landed on `main` at `2407f69a`. It adds automation failure accounting, trigger rollback, local-time scheduling fixes, XDG, Snap and system Flatpak discovery, safer Jump Mode rendering, quick-toggle exit handling and CI. The merge passed 42 frontend and 124 Rust tests. An Ubuntu runner installed a Debian package and reported `flare 1.5.0+g2407f69a`. Interactive desktop results are still needed.

FlareUp already has a command palette, calculator, clipboard history, snippets, AI chat, search, quicklinks, extensions, system controls, downloads, a tray with Show and Quit, and an automation editor with history. The next release should make the launcher reliable and let people inspect a useful automation before enabling it.

## P0 — Verify the upgrade and fix launch failures

1. Reproduce the Firefox Snap case on Cinnamon X11 with an existing cache. Test an upgrade, a fresh install and a second launch. Repeat shortcut, launch, clipboard, toggles and process checks on GNOME Wayland. Record what each desktop supports.
2. Preserve desktop file identity, resolve XDG overrides, cover user Flatpaks, refresh outdated caches and use the desktop launch service for quoted paths and field codes. Surface failures in the palette and count successful dispatches only.
3. Test trigger registration failure and recovery across restarts. Ensure history identifies the correct source. Guard against late events after disable, misleading run status and silently executing stale drafts.

**Release gate** — Firefox opens or gains focus from the palette. Failed launches have a visible recovery path. Settings survive upgrades. Disabled triggers stay inactive and cancellation plus shell failures produce accurate history.

## P1 — Make automations understandable

1. Preview an unsaved workflow using sample inputs and explain each side effect. Validate imports atomically. Keep imported workflows disabled and untrusted until reviewed.
2. Add editable examples for opening a project and copying the latest download path. A new user should be able to run either by keyboard without editing JSON.
3. Measure startup, search latency, idle memory and CPU. Add negative-coordinate and disconnected-monitor fixtures to the X11 parser. Show unavailable features per desktop.

**Release gate** — Preview performs no external actions. Both examples have an observable result, an actionable failure state and a history entry.

## P2 — Expand the useful workflows

1. Trigger a local workflow when a download finishes. Bind it to that exact file, suppress duplicates and prevent startup replay. Then add one explicitly selected folder.
2. Explain extension failures per command with missing requirements, Linux alternatives and a way to recheck. Build on the existing compatibility checker.
3. Evaluate an opt-in local voice bridge using approved command IDs after manual runs and preview are reliable.

## Engineering work alongside the roadmap

- Compare repeat builds against fresh builds with identical sources. Prioritize Rust cache reuse, Swift setup and the slow lint step. Keep full tests and verify installed artifacts. Keep production release options independent from development packaging.
- Pin Rust 1.99.0 until the locked `wl-clipboard-rs 0.8.1` issue is resolved. Verify newer Rust in a separate job. Reconcile the nightly AppImage workflow with the working Linux toolchain before relying on its output.
- Use `./init.sh` for frontend verification and the native job in [.github/workflows/ci.yml](.github/workflows/ci.yml) for Rust. Choose a distinct public version before the next release. The old and merged packages both report 1.5.0.

## Deferred

- Move, rename and delete actions require an execution journal and recovery. AI-generated workflows must pass the same preview and trust checks.
- Webhooks, DBus and systemd triggers follow reliable local events. Settings sync needs a clear boundary for credentials, clipboard data and trust.
- Defer macro recording and broad compositor support until each target has a tested integration. Evaluate optional tray behavior and background resource use before adding more tray features.
- Container commands and extension hot reload remain lower priority than dependable launching and understandable workflows.
