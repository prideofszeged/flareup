# Flare implementation plan

**Current baseline** [PR #8](https://github.com/prideofszeged/flareup/commit/8aed01c96f3106bfa48ac3fd9baa20d843cf6057) · 2026-12-26 · version 1.5.0

[Verification](https://github.com/prideofszeged/flareup/actions/runs/51997116037) passed 55 frontend and 127 native tests. [Packaging](https://github.com/prideofszeged/flareup/actions/runs/51997116023) verified installation and reinstallation. Cinnamon X11 users confirmed Snap Firefox launch and Quick Kill focus. The tested build `b2075441` has the same source tree as the merge. Record the exact revision with `flare --version`.

## Delivery order

| Order | Work                                        | Acceptance                                                                                              |
| ----- | ------------------------------------------- | ------------------------------------------------------------------------------------------------------- |
| 0–1   | Launcher and upgrade                        | Merged. Keep the desktop regression matrix below open.                                                  |
| 2     | Trigger lifecycle and history               | A disabled or replaced binding cannot start a run. Failures and cancellations remain visible.           |
| 2a    | Local command interface                     | An approved ID runs from a local client with a structured response. Unknown or revoked IDs fail closed. |
| 3–4   | Preview, import and examples                | Preview has no external effects. Both examples work by keyboard.                                        |
| 4a    | VoiceDesk and workspaces                    | Exact phrases run approved commands. A workspace can report partial success.                            |
| 4b    | Favorites and aliases                       | Renames preserve saved IDs. Conflicts are explicit.                                                     |
| 5     | Download and folder events                  | Concurrent downloads stay distinct. Duplicate notifications have no effect.                             |
| 6     | Extension diagnostics                       | Name missing requirements and offer a useful next step.                                                 |
| 7     | Contextual commands and workflow generation | Suggestions require consent. Generated drafts must pass the normal preview and trust checks.            |

Sections 0 and 1 document the regression cases for the shipped launcher. Develop sections 2 and 2a together against a single execution policy. Keep [build measurements](BUILD_PERFORMANCE.md) independent.

## 0. Capture the installed baseline

1. Start with Cinnamon on X11, the observed session. Record OS, desktop, display server, package version, binary revision, package source and install outcome. Quit the old process normally. Preserve the current profile and app cache on the first launch. Verify login starts the same executable and does not create duplicate instances.
2. Press the configured shortcut, type `firefox` and launch with Enter. Repeat by clicking, then repeat with Firefox already running. Record separately whether a result appeared, dispatch succeeded, and a window opened or gained focus. Confirm the palette can regain focus on the next shortcut.
3. If Firefox is absent, inspect the indexed directories, hidden items and entry parsing before any cache reset. The original cache lacked both the Firefox executable and Snap export directory. The Snap desktop entry exists and GIO recognizes it. The main branch adds Snap discovery. The user confirmed the launch on Cinnamon X11.
4. On a disposable test profile, check a clean installation and a reinstall. Verify settings, aliases, hidden items, ranking, snippets, hotkeys and automation definitions survive. Use synthetic clipboard data. Repeat the shortcut, Firefox, clipboard, process lookup, file search and automation checks on GNOME Wayland. Record unavailable operations per desktop.
5. Track time to first usable palette for ten cold starts and ten warm opens. For search, measure from input to the next paint with results using 50 fixed queries against 500 apps and commands, then 5,000. Record median, p95, idle CPU and resident memory after five minutes. Treat 500 ms startup and 50 ms search as provisional targets. Measure a baseline before changing performance policy.

**Test record** — Record the revision, desktop, scenario, expected outcome, actual outcome, pass/fail/blocked, and sanitized evidence. Do not include clipboard contents or real workflow inputs. A successful package check alone cannot establish that Firefox opened.

## 1. Make application launches predictable

**1a. Identify installed applications.** In `src-tauri/src/{app,desktop,cache}.rs`, retain the desktop file ID, selected file and source directory. Use [desktop entry ID and precedence rules](https://specifications.freedesktop.org/desktop-entry/latest/file-naming.html). Apply user overrides, including hidden entries, before filtering. Keep distinct IDs with the same display name and label each source. Cover user and system Flatpak exports, Snap, XDG overrides and nested desktop files.

Version the cache. Reject stale entries when the search roots or their precedence change, including when a root disappears. Rebuild old caches once and publish the refreshed list to the running palette. Add a **Refresh applications** command. Migrate old executable-based ranking, hidden items, quicklinks and preferred applications only on a unique match. Keep unresolved preferences recoverable and prompt for ambiguous choices.

**1b. Dispatch a desktop entry.** Replace `split_whitespace()` in `src-tauri/src/lib.rs` with the desktop service's GIO launch path using the indexed file, including exports absent from the session search path. Pass an app ID from `src/lib/command-palette.svelte.ts` and resolve it again in Rust. Respect [Exec quoting and field codes](https://specifications.freedesktop.org/desktop-entry/latest/exec-variables.html). Keep file and URI parameters separate. Use the same resolver for application targets in `automation/actions.rs` and `quicklinks.rs`, preserving existing confirmation prompts and an explicit legacy executable option.

Record usage only after accepted dispatch. Keep query and selection on failure. Show the application source and a **Refresh and retry** action. Disable duplicate submissions while dispatch is pending. [GIO dispatch success](https://docs.gtk.org/gio/method.AppInfo.launch.html) does not prove a window opened.

**Tests.** Use a temporary XDG tree and a harmless argument recorder for quoted paths, spaces, literal percent, URI/file fields with and without input, duplicate names, hidden overrides, missing executables, and an app removed after indexing. Verify one invocation per Enter/click, one ranking change on success, zero on failure, and correct retry. Exercise the actual cache implementation, replacing the test-only staleness copy.

## 2. Make triggers and history agree

Build on the [existing automation design](LINUX_AUTOMATION_ENGINE_PLAN.md) and the failure, rollback and local-time fixes in PR #7. Reuse the existing run and step tables.

1. Dispatch automation hotkeys directly from the native shortcut registration. Keep the palette and editor on separate typed and manual paths. Distinguish manual palette use, explicit alias match, hotkey and schedule. Do not infer a typed trigger from a partial search.
2. Check the engine setting, per-source policy, current saved revision and enabled flag immediately before starting automatic work. A deliberate manual run may test a disabled trigger after normal trust checks. Reject queued callbacks from replaced or disabled bindings. If the editor has unsaved changes, offer **Run saved version** or **Save and run**. Add read-only preview in section 3. Never silently run a different version.
3. Register the shortcut with the OS before saving the binding. Inject a test registrar that can fail at each transition. On a failed create, edit, enable or disable, verify the automation row, saved hotkey and live registration agree. If restoration itself fails, disable the affected trigger and show a repair action. On restart reconcile once. The general hotkey restore in `src-tauri/src/lib.rs` currently runs before automation initialization. Assign one owner per binding to prevent duplicate callbacks.
4. Show source, timestamp, step, status, exit code and limited output in the run detail. Redact sensitive values. Explain which step failed even when later steps continued. Cancellation must remain visible after a late completion.

**Tests.** Exercise manual, typed, hotkey and scheduled runs, a reserved alias, an occupied shortcut, a failed registration after save, a stale callback, restart, suspend/resume and both daylight-saving transitions. Run a harmless `exit 7` under stop and continue. Verify step order, terminal state and exactly one history row. Cancel during a delay and check the next action never fires.

## 2a. Expose a local command interface

- Use a short-lived CLI client talking to the running Flare process over a private Unix socket. No extra daemon, web server or desktop simulation. Check user identity and bound request size, timeouts and concurrency. Missing runtime, disabled access and invalid IDs return distinct failures.
- Settings → Automations owns the opt-in switch and individual approvals. Enumerate stable desktop IDs and enabled, trusted workflows containing only supported steps. Bind approval to a saved revision and the desktop entries the workflow opens. Check each entry again immediately before it launches. Block arbitrary inputs, command lines, paths, shell variables and unreviewed nested actions. Keep normal confirmations.
- Provide versioned JSON for `flare command list`, `describe ID`, `run ID` and `status RUN_ID`. Recheck approval at dispatch. Return a receipt for accepted workflows and restrict status to runs started by this interface. Never include step output, clipboard text or a transcript.
- Test CLI parsing, framing, peer isolation, timeouts, malformed requests, denied and stale approvals, single dispatch and status. Keep a headless smoke test so integration work can proceed without manipulating a real desktop.

## 3. Preview before trusting a workflow

Use **Preview** or **Ctrl+Shift+P** in the Automations editor to call the read-only `automation_preview` command with a draft and optional sample values. The shortcut focuses the preview. Press **Escape** there to return to the field you were editing. Return a list of steps, resolved safe arguments, unresolved references, intended effects, risk level, required confirmation and validation errors. Use the same parser and risk rules for preview and execution. Keep execution permission checks in Rust.

- Split parsing from resolution in `automation/variables.rs`. The live resolver can execute `{shell:...}` via Bash. Preview must leave shell and prior-step output symbolic. Use examples for clipboard, selection and paths. Do not start a process, open a file, read the real clipboard, write a run record or register a trigger.
- Add a keyboard-accessible preview in `src/lib/components/AutomationsView.svelte`. Show the actual draft and mark values only known at runtime. Highlight the affected field for missing variables, invalid input or a blocked step. Changing actions, variables, the trigger or failure policy clears workflow trust. Save changes before approving the revised workflow. Local command approval is tied separately to the saved revision.
- Keep the current disabled, untrusted import defaults. Validate the entire schema version, batch and conflicts before writing any items. Commit the batch atomically. Never accept trust from the file. Require explicit approval for high-impact steps even if convenience prompts are off. An unattended run that needs approval must pause or report a blocked step.

**Tests.** Preview [the smoke fixture](automation-smoke-test.json) with its embedded trust flags. Assert zero external calls and zero writes using spies. Import it and verify it remains disabled and untrusted. Cover a malformed second record, a duplicate trigger, an unknown placeholder, a nested shell value, an edited draft, declined approval and a redacted error. Compare the preview to a real run on known sample data.

## 4. Ship two workflows someone can use immediately

In Automations, **Start from example** creates an independent disabled, untrusted draft. Use Tab to choose the fields, Escape to go back or Ctrl+Shift+P in the editor to preview. Either example can request Ctrl+Alt+D. Review the shortcut before enabling the workflow. A new draft never replaces unsaved changes without confirmation.

| Example                   | User supplies                                    | Steps                                                                         | Failure behavior                                                            |
| ------------------------- | ------------------------------------------------ | ----------------------------------------------------------------------------- | --------------------------------------------------------------------------- |
| Open a project            | An absolute folder path and an HTTP or HTTPS URL | Open the folder and then the URL                                              | Explain which target failed and let the user edit it                        |
| Copy latest download path | An optional shortcut                             | Resolve `{download.latest.path}`, copy the path and show a brief confirmation | If the file is missing or no downloads exist, leave the clipboard untouched |

**Tests.** Complete both by keyboard on a fresh profile. Check that cancelling creates nothing, editing one copy leaves the template intact, a conflicting shortcut is recoverable, and each successful run has one history entry. Observe whether a new user can finish in two minutes without editing JSON. Use the result to decide whether more templates are worth adding.

## 4a. Connect VoiceDesk and add named workspaces

1. The VoiceDesk development branch uses the [shared client](../scripts/voicedesk_flare.py) through its guarded runner. [Set up a binding](LOCAL_COMMANDS.md#voicedesk-client) using an approved ID. Existing windows take priority. Ambiguous names require a selection and workflows require confirmation. Local Commands v1 still excludes both examples in section 4.
2. Repeat the automated checks on a desktop with both builds installed. Exercise “open Firefox” and a named workflow in dry run, while locked, after cancellation, with a stale ID, and with Flare unavailable. Confirm the new window via VoiceDesk or poll a workflow receipt. Never automatically retry a request whose outcome is unknown.
3. Model a workspace as an editable collection of existing typed actions. Preview a folder, URL, app and terminal project directory. Verify already-running apps, missing folders and partial failure. Require separate review before expanding the kinds of steps callable by local clients.

## 4b. Pin favorites and handle aliases

Persist pins by stable ID, migrate only unambiguous legacy keys and provide keyboard actions to pin, unpin and reorder. Check conflicts against typed triggers and reserved commands. Cover renames, missing targets, duplicate display names and removal. A pinned item gains no execution permissions.

## 5. Respond to completed downloads

**5a. Start with Downloads only.** The watcher in `src-tauri/src/downloads/watcher.rs` handles creation and rename. The manager also indexes existing files on startup. Keep that scan passive. Observe final rename or a closed write, filter temporary names, and wait for size and modification time to settle. Bound retries and skip ambiguous files with a visible reason. A create notification by itself is insufficient.

Publish an immutable event with path, completion time, file identity and generation. Persist a unique claim per workflow and event before dispatch. A second download with the same name must get a new generation. Use the triggering file as `{event.path}`, since a different file may already occupy `{download.latest.path}`. Limit queue size and concurrency. Recheck permissions, path and identity at execution. Treat filenames as data and prohibit inserting event text into shell code. If interrupted after a side effect, mark the attempt uncertain for manual review and never blindly retry it.

**5b. Generalize only after 5a passes.** Add one explicitly chosen watched folder and simple extension filters. Default to nonrecursive watching. Exclude symlinks escaping the folder, hidden temporary files and workflow outputs. Stop subscriptions on disable, deletion or loss of permission. Give each trigger an off switch. Start with a notification and an optional copy action. Defer move, rename and delete until recovery is designed.

**Tests.** Replay a partial download, final rename, direct write, duplicate events, concurrent downloads in reverse order, same-name replacement, a deleted file, restart during a run, permission failure, a burst beyond queue capacity and a self-generated event. Confirm two files produce two correctly attributed runs, no old files replay, no unintended clipboard overwrite, and no duplicate effects.

## 6. Explain extension failures

Use the existing compatibility score, `extensions.rs`, `shim_registry.rs`, `cli_substitutes.rs` and `ExtensionDetailView.svelte`. Explain command-level failures with the missing API or executable, available Linux substitute, and a **Check again** action. Make the distinction between a static compatibility estimate and an observed failure clear. Inspect metadata without running extension code or installing dependencies.

**Tests.** Cover a supported command, a missing CLI, a usable substitute and an unsupported macOS-only API. Ensure users can still run supported commands in a partially supported extension. Isolate the intermittent README panel test with a controlled response and wait for the panel's visible state.

## 7. Add context and natural-language workflow drafts

- Offer optional local suggestions keyed by active desktop identity. Only read selected text after consent. Test blank selections, unsupported Wayland sessions, sensitive fields and changes of focus before activation.
- Accept a workflow description and produce only the versioned draft schema. Reuse the importer, field validation and side-effect-free preview. Highlight unsupported or ambiguous steps. Test malformed output, invented actions, embedded shell placeholders and injected approval flags. No generated workflow runs until reviewed.
- For smart file organization, prototype a journal and restore operation before enabling moves or renames. Test collisions, interrupted actions and a file changed after preview.

## Release and recovery

- Retain the old-cache and Snap Firefox regression cases. Run `./init.sh` and the native checks from CI for each change. Preserve a clean install and an upgrade case. Record actual desktop outcomes in [progress.md](../progress.md).
- Before claiming multi-monitor support, extract the X11 geometry parser in `window_management.rs` and test negative offsets, disconnected outputs, malformed values and a missing primary. Test GNOME Wayland separately. Show unavailable operations with reasons.
- Before upgrading, retain the prior installer and a private profile backup. Test rollback on a disposable profile first. Keep schema changes additive and preserve legacy preferences. A cache can be rebuilt. Workflow definitions and personal settings must survive. Disable event subscriptions before rolling back.
- Ship launcher fixes independently of automation features. Hold automated triggers if a disabled workflow fires, preview performs an action or an event is duplicated. Hold package distribution if the clean install, upgrade or revision check fails.
- Keep network triggers, sync and automatic file changes outside the command interface.
