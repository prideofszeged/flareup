# Flare roadmap

Updated 2026-12-26. This document tracks work against code and verification rather than a percentage of Raycast features. The previous roadmap remains in Git history at commit `6f671a2`.

## Current baseline

Flare is a Linux launcher built with Tauri, SvelteKit, Rust, and a Node sidecar. The code contains a command palette, calculator, clipboard history, snippets, AI chat, file search, extensions, downloads, system monitors, quick toggles, process controls, window management, and an automation engine. Presence in code is not a claim that every workflow works on this machine.

The local automation branch is ahead of GitHub `main`. Its pending work includes automation controls, logging, settings, and a declared version of `1.5.0` versus `0.1.4` on `main`. Resolve the release number before publishing a release. The baseline verification path is `./init.sh`; it runs frontend type checking, formatting/lint, and frontend tests. Native Rust tests require a separate command and native build prerequisites.

## P0 — Stabilize and publish the current branch

1. Make the automation run record reflect nonzero shell exits, preserve stdout/stderr, and report failed steps even when the policy continues. Test failure and cancellation transitions.
2. Roll back saved automation state when trigger registration fails. Verify enabling, editing, importing, and disabling with hotkey and schedule triggers.
3. Discover applications from XDG data paths, Snap, and Flatpak; verify Firefox appears and launches from a desktop session. Show launch errors without hiding the palette.
4. Remove Jump Mode's raw HTML rendering of filenames. Check quick-toggle process exit status and keep commands off the async runtime's blocking path.
5. Pass type checking, formatting, ESLint, frontend tests, Rust formatting, and native tests. Add PR checks. Keep local agent settings out of Git. Push the branch and review it before merging.

**Exit criteria:** a fresh checkout passes the checks; an automation that exits 7 records a failed step and run; a failed trigger registration leaves the previous saved configuration usable; Firefox's Snap desktop entry is found; a filename containing HTML is rendered as text. Manual launcher and automation smoke tests pass on the user's desktop.

## P1 — Prove the Linux desktop experience

1. Run a repeatable Ubuntu GNOME Wayland session: startup, palette hotkey, Firefox launch, clipboard, process actions, file search, import/export, schedule wake-up, package install, and uninstall/reinstall preserving data.
2. Add X11 monitor parser fixtures for negative coordinates, disconnected outputs, and malformed geometry before changing Wayland window behavior. Treat GNOME, KDE, and Sway as separate integration targets.
3. Measure startup time and palette search p95 on this machine with a defined dataset, then fix the slowest measured path. Capture memory and background CPU before adding a tray process.
4. Make the docs and release notes match observed behavior. Replace claims such as “80% parity” with tested capabilities and known limitations.

**Exit criteria:** a saved smoke-test record and benchmark numbers; Wayland limitations are explicit; no claim of a supported compositor is based only on the presence of code.

## P2 — New capabilities, after P0 and P1

1. **Automation preview:** show resolved variables, command arguments, expected side effects, confirmation gates, and import risk before a workflow is enabled. Keep preview free of side effects.
2. **Linux event templates:** begin with download completion and file arrival, with debounce, deduplication, permissions, and run history. Add DBus and systemd signals only after the trigger lifecycle is reliable.
3. **Extension diagnostics:** explain why a Raycast extension does not run and suggest available Linux substitutions.
4. **Background indicator:** add an optional tray only when scheduling and startup behavior are proven stable.

Destructive file actions need an execution journal and recovery path before they are offered as automation steps. AI-generated workflows should go through the same preview and trust checks as manually created workflows.

## Decision log

- The former roadmap claimed `0.1.1`, zero Rust tests, and a parity percentage; those statements are stale.
- A separate independent source review on 2026-12-26 identified Jump Mode HTML rendering, quick-toggle result reporting, and stale roadmap claims as immediate issues. Agy Neon review remains pending because the local CLI could not start in this sandbox.
