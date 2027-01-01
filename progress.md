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

## Launcher keyboard focus — 2026-12-30

- Based on main at `8aed01c9`, which has the same tree as the installed `b2075441`. Includes the pending extension search and early typing changes from `7fe61fd`. The automation branches remain separate.
- The old shortcut and second invocation hid visible but unfocused windows. The Linux runtime also queues showing separately from requesting focus and can skip focus while the window is still hidden. A new open invalidates any old 150 ms close-on-blur callback.
- Startup, relaunch, shortcut, tray and deep link use the same activation path. On X11, present the GTK window using server time when available, focus WebKit and signal the mounted search field. Only the shortcut toggles an already active launcher. The input respects dialogs, quicklink arguments, active editors and new keyboard selections.
- Three palette tests failed before the fix and passed afterward. `./init.sh` passed type checks, lint and all 64 frontend tests. The production frontend build passed. The X11 test harness accepted a simulated successful run and rejected simulated dropped input. Rust formatting, locked metadata and all three standalone launcher state tests passed. Full native compilation is pending because Cargo could not fetch the locked aho-corasick 1.1.3 crate. The sandbox could not reach the desktop X server or bind a private D-Bus socket.
- On a Cinnamon X11 desktop with the matching original package, run `bash scripts/try-launcher-focus.sh` to build in a temporary clone, exercise a private display and try the preview without replacing Flare. For an existing build, `bash scripts/check-launcher-focus.sh /path/to/flare` checks activation and first-try typing. Verify repeated Ctrl+Alt+Space, the tray, and typing into Coffee on Cinnamon. Wayland remains unverified.

## Launcher package verification — 2026-12-31

- [Draft PR #12](https://github.com/prideofszeged/flareup/pull/12) targets main. The local baseline and GitHub both passed all 64 frontend tests. The first GitHub native build failed because the Rust X11 wrapper does not expose the GDK window's event mask directly. Check the mask on the GDK window before downcasting, retaining the guard against a missing PropertyNotify event.
- [Verification at 60ed06e6](https://github.com/prideofszeged/flareup/actions/runs/52958810442) passed 130 native tests and 64 frontend tests. The Ubuntu package installed and accepted typing on startup, but the first warm-open comparison failed. The X11 check now starts the bus inside the display, waits for the asynchronous clipboard read without sending any extra input, and reports mismatches from the isolated profile. It also waits for the document portal to release its mount.
- `bash scripts/try-launcher-focus.sh --ci RUN_ID` uses a successful package run for this branch. It checks the manifest and binary revision before launching a temporary preview. A local package fixture passed the preview path and seven rejection checks.
- [The X11 run at 25ebad7f](https://github.com/prideofszeged/flareup/actions/runs/52959483875) confirmed startup and first-try typing in the visible-but-inactive launcher. The next shortcut reached the hidden launcher, but the fixture retained keyboard focus. GTK only sends an explicit focus request for a visible widget. Show it synchronously before presenting and subscribe to property changes so the X11 timestamp is available.

## Launcher focus merge and desktop upgrade — 2026-12-31

- The [f62ef49a package](https://github.com/prideofszeged/flareup/actions/runs/52960167332) passed all eight X11 checks. The user confirmed that keyboard focus worked in the Cinnamon preview. [PR #12](https://github.com/prideofszeged/flareup/pull/12) merged into main at `11a7a7b6` with no file changes relative to the tested build.
- [Verification on main](https://github.com/prideofszeged/flareup/actions/runs/52962230981) passed 130 Rust tests and 64 frontend tests. Local `./init.sh` passed the type check, lint and all 64 frontend tests.
- [The first package job](https://github.com/prideofszeged/flareup/actions/runs/52962231091/job/163977612142) built, installed and reinstalled the package. The X11 test passed startup and visible reactivation, then timed out waiting for the shortcut to hide Flare. GTK reported focus loss about 17 ms before the toggle and focus returned after presentation. Cleanup also reported a document portal directory error.
- The [unchanged retry](https://github.com/prideofszeged/flareup/actions/runs/52962231091/job/163979540402) passed all eight X11 typing checks and uploaded the package. Shortcut dismissal may be intermittent. Retain this check and capture active window and focus events together if it recurs.
- The cached Cinnamon preview package matches the PR artifact checksum. The local APT simulation changes only Flare, and Cinnamon autostart already points to `/usr/bin/flare`. The system install still reports `b2075441`. The restricted session cannot run sudo. Quit the temporary preview and reinstall the tested package from the desktop terminal with `sudo apt-get install --no-remove --reinstall "$HOME/.cache/flare-focus/flare-focus-f62ef49a.deb"`. Confirm `/usr/bin/flare --version` reports `flare 1.5.0+gf62ef49a` and start Flare with `gtk-launch flare`.

## FlareUp identity and icon — 2026-12-31

- The installed focus build reported `flare 1.5.0+gf62ef49a` before this branch. The rename uses FlareUp for desktop labels, `flareup` for the package and CLI, and `flareup-host` for the extension process. The Linux product name is lowercase so Tauri keeps the package, resource directory and desktop ID consistent. The desktop template supplies the display name. Native icons, the favicon, Settings and About use the same flame and arrow mark.
- The Debian package replaces the old package and keeps its command as a forwarder for existing login entries. Quit the running launcher before upgrading. Linux uses the original data directory through a link created before WebKit starts. It never overwrites an existing new profile. The keyring IDs stay stable and automation imports accept the old action type. The old build cannot be expected to read newly exported actions.
- Local package layout testing used a placeholder executable in an isolated build tree. The APT simulation against the installed launcher proposed removing only `flare` and installing `flareup`. The profile tests passed on new, existing and conflicting paths. The Ubuntu workflow checks the real package, desktop entry, replacement of a minimal legacy package, login command, profile reuse and keyboard behavior.
- [The first rename checks](https://github.com/prideofszeged/flareup/actions/runs/52967375774) passed 134 Rust tests and 64 frontend tests. The package installed, reinstalled, replaced the old package fixture and reused the old profile. The [X11 test](https://github.com/prideofszeged/flareup/actions/runs/52967375653) reproduced the earlier failure on the second shortcut when GTK lost focus temporarily. A visible X11 launcher now checks its window ID against the window manager's active window on toggle. The regression test holds the shortcut through the grab and waits for process shutdown before cleanup. The existing fallback applies when the desktop does not provide the active window.

## Raycast compatibility engine — 2027-01-01

- The store archives for gebeto/translate and mooxl/coffee were used unchanged in temporary profiles. Their hashes are pinned in scripts/check-raycast-store.sh. The original host failed on dequal/lite. The rebuilt standalone host resolved the package and rendered Translate and Coffee's Caffeinate Until form.
- Added per-command inspection, direct Linux command adapters, persistent extension storage, React-rendered action slots and a local date/time field. The scanner covered seven Translate commands and ten Coffee commands. Static scans are advisory.
- The five compatibility tests passed, including a live English/Greek round trip and Coffee start, timed form submission, and stop across host restarts. A separate frontend replay verified Translate's primary copy action and Coffee's date/time control. The original 64 frontend tests passed.
- Coffee's process and ownership checks ran with a simulated D-Bus session manager. The sandbox denied local sockets and the VM failed to start. Actual Cinnamon sleep prevention, menu-bar behavior and battery policies remain unverified. No installed plugins or desktop settings changed.

## Store compatibility coverage — 2027-01-01

- Tested the four additional Store archives against the merged host and extended the opt-in tests to all six pinned packages. The checks use dummy data and never initiate an SSH connection.
- Fixed the QR form crash, empty field handling and data URL rendering. A frontend replay rendered both checkboxes and the PNG preview. ZBar independently decoded the typed, clipboard and selected-text PNGs to the same input.
- Color conversion produced twelve formats. Favorites and organization rendered empty states. The picker and wheel failed on a nested Raycast API import. The package includes macOS and Windows helpers. SSH entries persisted but launching a connection required AppleScript. All 41 DevUtils commands reported that the separate app was missing.
- Diagnostics now warn about native helpers, companion apps and tool names passed without absolute paths. Translate uses afplay for optional speech. Its live text translation still passed.

## Linux SSH and screen picking — 2027-01-01

- Added command-hash-specific bridges for the reviewed SSH Manager and Color Picker releases. Updates need review before those bridges run. DevUtils was left alone.
- The 11 compatibility checks passed with six pinned archives. SSH Manager saved and reopened a dummy host, reported a missing terminal and passed the expected argument vector to a recording terminal. No SSH connection was made. Pick Color converted simulated desktop portal RGB to #FF8000 and skipped copying on cancel and failure.
- The packaged Node host also passed the SSH fixture and the no-desktop color failure check. The isolated X11 probe could not run because this sandbox blocks Xvfb sockets. Actual Ghostty launch, screen sampling and a live Wayland portal still need desktop verification.

## Spotify Player on Linux — 2027-01-01

- Reproduced the Store package's nested React import failure for Next, Now Playing and Search. Added Linux replacements for 20 of 35 commands, matched by command hash. They target only Spotify Desktop through MPRIS. Other commands retain their original code with guidance on the known import failure.
- The 12 compatibility checks passed using seven pinned Store archives. The Spotify test simulated the session bus and verified typed calls, clipboard output, track metadata, action dispatch and missing-service handling. The packaged Node host recognized 20 adapters and passed the offline view, unavailable bus and unsupported command checks.
- Live Spotify Desktop playback, device-specific controls and account features remain unverified. No user session was contacted. The remaining 15 commands have no Linux replacement.

## GitHub release updates — 2027-01-01

- Added a manual stable release check under Settings → About, with explicit install and restart steps for the Ubuntu amd64 package. The installer rechecks the release, package digest, byte count and Debian fields before requesting authorization. Version tags trigger release publication after package verification.
- The standard checks passed with 68 frontend tests and four offline sidecar tests. All 139 Rust library tests passed. Local Rust 1.101 needed an explicit unit type in a temporary copy of wl-clipboard-rs, restored after testing. Local pkg-config files pointed to the installed Ubuntu runtime libraries. Neither workaround is part of the project.
- Verified the publish script with a recording GitHub CLI and a deliberately mismatched checksum. GitHub returned 404 for the latest release. No release was published. Live package authorization, upgrade and restart remain untested.

## 1.5.1 updater candidate and Store command fixes — 2027-01-01

- Matched the installed Spotify Search and Color Wheel entry points to the reviewed Store packages. Search now submits explicitly to the Spotify web player. The wheel uses the bundled image and native picker, preserving Store formatting and history.
- Aligned the four package version fields for the 1.5.0 → 1.5.1 test. A PR artifact alone will not appear as a stable release.
- All 12 compatibility checks passed, including empty and encoded Spotify queries, wheel rendering and simulated portal copying. Added the existing X11 click and Escape probe to the package job. Live desktop behavior still needs verification.
