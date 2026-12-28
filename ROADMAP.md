# Flare roadmap

Updated 2026-12-27 · [Implementation plan](docs/LAUNCHER_AND_AUTOMATION_PLAN.md) · [Build measurements](docs/BUILD_PERFORMANCE.md) · [Feature tracker](feature_list.json)

## Current baseline

[PR #8](https://github.com/prideofszeged/flareup/pull/8) landed on `main` at `8aed01c9`. Firefox Snap launch and Quick Kill typing were confirmed on Cinnamon X11. The merged tree passed 55 frontend and 127 Rust tests, plus Debian installation and reinstallation. The launcher now uses desktop entry IDs and GIO, offers refresh and retry, and explicitly focuses primary search fields. The package job took 3m 24s with warm caches on the PR and 7m 49s on the merge with cold caches.

[PR #9](https://github.com/prideofszeged/flareup/pull/9) adds reliable triggers and the local command interface. [PR #10](https://github.com/prideofszeged/flareup/pull/10) builds on it with a read-only workflow preview and all-or-nothing import. [PR #11](https://github.com/prideofszeged/flareup/pull/11) adds two editable examples and checks the [VoiceDesk client](docs/LOCAL_COMMANDS.md#voicedesk-client) against the installed CLI. VoiceDesk now has a separate development build with phrase bindings. Next, verify the pair on a live desktop and build named workspaces.

## P0 — Dependable execution and local commands

1. **Trigger reliability.** Identify manual runs, exact typed aliases, hotkeys and schedules in history. Reject stale callbacks, reconcile shortcuts after restart and preserve cancellation. Make edited drafts explicit before running.
2. **Universal command interface.** Let local clients list, inspect and run approved IDs, then check workflow status. Start with desktop apps and a limited set of trusted workflows. Keep access off by default. Use the existing launcher and automation engine.
3. **Remaining desktop checks.** Verify upgrades preserve settings. Exercise reopening, existing app windows, process tools, quick toggles, clipboard and tray behavior on Cinnamon X11 and GNOME Wayland. Record unsupported operations. Test negative coordinates and disconnected monitors.

**Exit criteria** — A disabled binding cannot start a new run. A single invocation produces one correctly attributed history entry. The local client cannot supply arbitrary scripts, app arguments or file paths. A disabled integration exposes no catalog.

## P1 — Make workflows useful without writing code

1. **Preview and safe import.** Inspect a draft using sample values without executing any step. Validate an entire import before writing. Keep imported workflows disabled and untrusted until reviewed.
2. **Editable examples.** Open a project folder and URL, or copy the latest download path. Support creation, preview and execution entirely by keyboard.
3. **VoiceDesk integration.** Map approved phrases to stable IDs. Preserve dry run, cancellation, lock checks and confirmations. Distinguish an accepted launch from an observed window or a completed workflow.
4. **Named workspaces.** Open a saved group of apps, folders, browser URLs and terminal sessions. Reuse running windows when possible and report partial failures without repeating successful steps.
5. **Favorites and aliases.** Build on existing aliases and ranking. Pin commands and workspaces, flag conflicts and preserve bindings across renames. Keep voice approval separate.
6. **Performance.** Measure cold and warm startup, search latency, idle memory and CPU on representative profiles.

**Exit criteria** — Someone can preview an example, run it and inspect the result. A VoiceDesk dry run makes no changes. A misheard or ambiguous request never executes a guessed command.

## P2 — Files, context and creation tools

1. **File automation.** Start with completed downloads bound to the exact file, then one selected folder with filters. Suppress partial files, duplicates, startup replay and feedback loops. Add organization rules for moving or renaming files only after journaling and recovery.
2. **Contextual commands.** Offer relevant actions for the active application or selected text. Require an explicit user action to read a selection. Keep content local by default.
3. **Natural-language workflow builder.** Turn a description into a typed, editable draft. Show unsupported steps, validate and preview, then request approval. Generated content cannot grant itself trust or enable a trigger.
4. **Extension diagnostics.** Explain missing requirements per command with a tested Linux alternative and a way to recheck.

## Engineering work alongside the roadmap

- Compare repeat builds against fresh builds with identical sources. Prioritize Rust cache reuse, Swift setup and the slow lint step. Keep full tests and verify installed artifacts. Keep production release options independent from development packaging.
- Pin Rust 1.99.0 until the locked `wl-clipboard-rs 0.8.1` issue is resolved. Verify newer Rust in a separate job. Reconcile the nightly AppImage workflow with the working Linux toolchain before relying on its output.
- Use `./init.sh` for frontend verification and the native job in [.github/workflows/ci.yml](.github/workflows/ci.yml) for Rust. Choose a distinct public version before the next release. Development packages still report 1.5.0.

## Deferred

- Keep destructive file operations out of unattended workflows until recovery has been demonstrated.
- Webhooks, DBus and systemd triggers follow reliable local events. Settings sync needs a clear boundary for credentials, clipboard data and trust.
- Defer macro recording and broad compositor support until each target has a tested integration. Evaluate optional tray behavior and background resource use before adding more tray features.
- Container commands and extension hot reload remain lower priority than dependable launching and understandable workflows.
