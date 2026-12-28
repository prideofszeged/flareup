# Session progress — 2026-12-26

## Objective

Preserve local FlareUp work, stabilize the launcher and automations, publish a review branch, and reprioritize the roadmap.

## Before the merge

- Recreated the branch and the original checkout's working changes in `work/flareup`. The original checkout and its uncommitted changes were left untouched. Local agent settings were excluded.
- Committed automation failure accounting and trigger rollback, local-time schedules, XDG/Snap/Flatpak discovery, palette error logging, quick-toggle exit reporting, safe Jump Mode filename rendering, frontend lint fixes, and PR checks.
- Published the same Git tree to GitHub branch `codex/linux-automation-engine-plan` and opened draft PR #7. GitHub connector commits have different SHAs from the local Git commits, but matching tree SHAs were verified.
- Reviewed the old parity-based roadmap and updated `ROADMAP.md` with measured release gates, correct `.desktop` `Exec` parsing, automation preview, Linux event templates, starter workflows, and deferred work.

## Pre-merge verification

- Local `pnpm check` passed with 0 errors and warnings; `pnpm lint` passed; 42 frontend tests passed; `cargo fmt --all --check` passed.
- PR #7 CI passed on GitHub commit `c465f9e`: frontend check, lint, and 42 tests; native Swift wrapper and Node sidecar builds; Rust formatting and 124 Rust tests (0 failed).
- Native CI uses Ubuntu 24.04 and Swift 6.1.2 to match the bundled SoulverCore module. Rust is pinned to 1.99.0 because the locked `wl-clipboard-rs 0.8.1` fails under Rust 1.100+. Upgrade or patch this dependency before lifting the pin.
- Local Rust tests could not run offline because the writable Cargo registry lacks `aho-corasick v1.1.3`; the fresh GitHub checkout provided the native verification. Manual Firefox launch and GNOME Wayland smoke tests have not run.

## Merge and installation checks

- [PR #7](https://github.com/prideofszeged/flareup/pull/7) is merged. The default branch is `main`. The merged tree matches the reviewed head. [CI for 2407f69a](https://github.com/prideofszeged/flareup/actions/runs/51987237389) passed all 42 frontend and 124 native tests.
- A local run of the frontend suite initially failed in the Extensions README panel test. A frontend rerun and the complete `./init.sh` rerun both passed. Retain the failure as an intermittent test to investigate.
- [The Ubuntu packaging job](https://github.com/prideofszeged/flareup/actions/runs/51987429792) verified `flare 1.5.0+g2407f69a` before and after installation on its runner. The SHA-256 of the original `flare_1.5.0_amd64.deb` is `d31533b505326fdd696fab6e4812f3798d391d0a48d99d2c49252c42ea29caaa`. Rebuilds may have different checksums.
- The desktop's existing build was `flare 1.5.0+g4fe85802.dirty`. The system install path was read-only in the review environment. The upgrade was verified subsequently. Interactive launch remains open.
- On the existing profile, Firefox was absent from the launcher cache along with the Snap export root. Its desktop entry existed and was recognized by GIO. No matching hidden item was found.

## Planning branch verification

- Local `./init.sh` passed type checks, lint and all 42 frontend tests. The branch updates project documents and the feature tracker only.
- Two repeat builds of the merged revision passed all 42 frontend tests and 124 Rust tests. The first repeat used the Rust cache. [The second](https://github.com/prideofszeged/flareup/actions/runs/51989127592) also restored the Swift wrapper, verified an install and a same-version reinstall, and finished the Debian job in 3m 21s. Measurements and caveats are in [the build report](docs/BUILD_PERFORMANCE.md).

## Next gates

1. Follow [the implementation plan](docs/LAUNCHER_AND_AUTOMATION_PLAN.md) starting with the Cinnamon X11 upgrade test. Record a separate GNOME Wayland result.
2. Follow [build measurements](docs/BUILD_PERFORMANCE.md) before changing default CI. The experimental workflow runs on an isolated branch using the exact merged source.
3. Keep the release number decision open. Both packages report 1.5.0. Agy Neon was unavailable for the earlier review.

## Follow-up — build performance

- The merged revision is installed. The upgraded app cache contains the Firefox Snap executable and the Snap application directory. Opening a real browser window still needs an interactive check.
- The startup run of `./init.sh` passed all 42 tests. CI now reuses a checksummed, unpatched Swift wrapper with its runtime, keeps the existing Rust job cache, and cancels superseded PR runs. Development Debian builds verify the exact revision after an install and reinstall. The regular release profile is unchanged.

## Follow-up — desktop launch behavior

- [Draft PR #8](https://github.com/prideofszeged/flareup/pull/8) adds stable desktop IDs, user and system Flatpak exports, precedence before filtering, versioned cache invalidation and a **Refresh Applications** command. Legacy executable preferences resolve on read only for unique matches. The original values are left intact.
- GIO dispatch handles application launches, quicklink targets, desktop IDs in extensions and optional application targets in automations. An existing automation using a literal executable keeps its previous behavior. A failed launch preserves the query and exposes **Refresh and retry**. Usage is recorded after dispatch.
- Local frontend checks passed with 47 tests. Rust formatting passed. The offline native environment lacks a locked dependency, so check the PR's native job. A temporary argument recorder verified the desktop service handles quoted paths, percent escapes, a file with spaces and an HTTPS URI.
- Manual checks still needed on Cinnamon X11 and GNOME Wayland include actual Firefox window activation, shortcut focus, preferences and calculator behavior.

## Follow-up — keyboard focus after switching views

- The user confirmed Firefox launched on the installed baseline. Switching to Quick Kill left the search field unfocused. Quick Kill, Process Manager, Jump Mode and the shared search header now explicitly focus the input on entry and recover lost focus on activation. Menu and quicklink scopes release when their view is removed.
- Shortcut activation focuses the native window and webview directly. The delayed mouse click has been removed. Quick Kill handles search shortcuts on the input and avoids duplicate actions from nested buttons. The port dialog takes focus and returns it to the previous control on close.
- Local `./init.sh` passed type checking, lint and 55 frontend tests, including eight new keyboard regressions. The tests mock all process actions. Rust formatting passed. Native tests and package installation run on GitHub.
- Desktop check for the preview on Cinnamon X11 and GNOME Wayland: open Quick Kill from the palette, type `fire` immediately without clicking, then press Escape. Avoid Enter while a real app is selected. Repeat after hiding and showing Flare, check Process Manager and its Ctrl+K dialog, then try file search and clipboard history.

## Automation reliability and local commands

- PR #8 merged as `8aed01c9`. The user confirmed Firefox launch and keyboard focus in Quick Kill. The preview matches the merge tree. The merged build passed 55 frontend and 127 native tests, Debian installation and reinstallation.
- The new branch adds source and revision checks, hotkey ownership, guarded history updates, restart recovery, exit codes and an explicit choice before running an edited draft. Local commands are off by default. Approval is per desktop entry or saved workflow. The [interface contract](docs/LOCAL_COMMANDS.md) describes how a client can use it.
- At `a73b6910`, [GitHub verification](https://github.com/prideofszeged/flareup/actions/runs/52000817451) passed 61 frontend and 140 Rust tests. The [installed package](https://github.com/prideofszeged/flareup/actions/runs/52000817336) passed CLI dispatch, approval invalidation, restart, hotkey and history checks under Xvfb.
- Review added settings rollback, on-demand context capture, tighter socket handling, exact trigger matching and the [VoiceDesk reference adapter](scripts/voicedesk_flare.py). Local `./init.sh` passed type checks, lint and 62 frontend tests. Rust formatting passed. Native verification runs on GitHub because the local Cargo cache lacks locked dependencies.
- Exercised VoiceDesk's GuardedRunner and DryRunner with OS execution stubbed. The package test now invokes the adapter against Flare. VoiceDesk's separate speech routing is unchanged. Follow up with real voice tests on Cinnamon and Wayland once the client is connected.
- A workflow approval now includes the desktop entries referenced by its steps. The installed-package regression covers a delayed app launch and replacement of its desktop entry after acceptance.

## PR #9 review fixes

- Baseline `23001155` passed `./init.sh` with 62 frontend tests. The review identified seven defects outside that coverage.
- Starts now wait asynchronously for edits and other starts. Revalidate the saved revision and policy after waiting. A cancelled waiter never reaches dispatch. The installed-package check gives two workflows the same deadline and starts four concurrent local requests.
- Refresh palette data after a successful toggle. Keep the revision shown in the palette as the dispatch guard. Restore shortcut defaults as a group and roll back live registrations if the reset fails. A startup conflict leaves the workflow and approval intact. **Retry trigger** reattempts registration without saving the workflow.
- Save and reset can replace malformed settings while surfacing database errors. The socket listener backs off and retries failed accepts. Run details mask prefixed variables, quoted values and JSON credentials before display truncation. Stored output is unchanged.
- Both targeted UI suites passed 43 tests. Full local `./init.sh` passed type checks, lint and 67 frontend tests. Rust formatting passed. Native verification and installation run in [PR #9](https://github.com/prideofszeged/flareup/pull/9). Keep the PR open for review.
- At `6872ab90`, [151 Rust and 67 frontend tests](https://github.com/prideofszeged/flareup/actions/runs/52004317420) passed. The [installed package](https://github.com/prideofszeged/flareup/actions/runs/52004317392) preserved the workflow and approval across a shortcut conflict, accepted all four concurrent command requests and completed both simultaneous schedules exactly once.
- Review of the editor found a separate mismatch with Rust's saved schedule format. Interval, daily and weekly triggers all reopened as manual in three new failing tests. The editor now preserves the trigger and its values on save. The three regressions pass, and local `./init.sh` passed 70 frontend tests, lint and type checks.

## Workflow preview and batch import

- Based on PR #9 at `9b72d7ce`. The baseline passed 70 frontend tests. The new branch keeps that PR separate.
- Open Automations, edit a step and press Ctrl+Shift+P to preview. Optional samples stay in the editor. The Rust inspector shares the live parser and approval rules. Shell variables and earlier results remain symbolic. Editing steps, variables, failure policy or triggers clears trust on save.
- Import checks schema version 1, every workflow, placeholders, source IDs and conflicting triggers. One SQLite transaction assigns fresh IDs and forces every row disabled and untrusted. Tests cover the smoke fixture, malformed records and rollback on a failed second insert.
- Interactive runs require approval before resolving shell variables and before high-impact actions. Scheduled and local-command runs cannot prompt. The package regression checks two simultaneous successful schedules and one blocked shell variable with a single failed step and no marker file.
- Local `./init.sh` passed type checks, lint and 74 frontend tests. The local Cargo cache cannot supply the locked dependencies. Use GitHub Actions for native tests and the isolated Debian package check. Desktop confirmation and focus checks on Cinnamon and Wayland remain open.
- [PR #10](https://github.com/prideofszeged/flareup/pull/10) at `3972f0e4` passed [164 Rust tests and 74 frontend tests](https://github.com/prideofszeged/flareup/actions/runs/52045635843). The [installed Debian package](https://github.com/prideofszeged/flareup/actions/runs/52045635754) blocked the scheduled shell variable, created no marker file and completed both simultaneous schedules. The keyboard regression initially failed because preview focus remained in the editor. Ctrl+Shift+P now moves to the result and Escape returns to the original field. All 19 editor tests and all 75 frontend tests passed locally after the fix, with type checks and lint.
- Extended the package check to place the confirmation boundary after an initial delay in both a scheduled workflow and an approved local workflow. Expect only the blocked step in history. The same local workflow must still launch successfully when trusted desktop prompts are off.

## Editable workflow starters and VoiceDesk verification

- Based on PR #10 at `443826b7`. The baseline passed 75 frontend tests. After the changes, `./init.sh` passed type checks, lint and all 82 frontend tests, including 26 editor tests.
- **Start from example** creates an independent draft, preserves literal braces in project inputs and protects unsaved edits. Both examples start disabled and untrusted. A missing folder stops the project workflow. The download action rechecks the file before writing to the clipboard.
- The installed package check now exercises the shared VoiceDesk client through list, describe, run and status. It also presses the download shortcut with an empty history, an existing file and a deleted file, checking history and clipboard contents each time.
- The separate VoiceDesk branch adds optional bindings, existing-window reuse, explicit workflow selection, revalidation and receipt monitoring. Its local run passed 1,204 tests with 120 excluded for GPU, Xvfb, Chrome and a private session bus. Two synthetic voices passed three phrases each with local Whisper and a simulated Flare peer. Prefer “start workflow morning” or “run my workflow morning” in the rehearsal. The shorter “run workflow morning” was sometimes misheard.
- The installed desktop build lacks Local Commands. A paired live microphone and desktop test, keyboard checks on both desktop sessions and a timed first-use test remain open. Keep the existing v1 action restrictions. Neither starter is eligible for voice dispatch.
- [PR #11](https://github.com/prideofszeged/flareup/pull/11) at `2f135881` passed [166 Rust tests and 82 frontend tests](https://github.com/prideofszeged/flareup/actions/runs/52201681648). Review reproduced a separate loss of project fields when immediately selecting a second example. The editor now treats the initial configuration as unsaved. The regression passed, and local `./init.sh` passed all 83 frontend tests, type checks and lint.
- The [installed package at the same revision](https://github.com/prideofszeged/flareup/actions/runs/52201681636) verified the shared client's dispatch and completion checks. The X11 clipboard held its original text with no download, changed to the exact path on success and stayed unchanged after the file was deleted.
