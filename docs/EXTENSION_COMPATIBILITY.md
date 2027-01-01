# Extension Compatibility Layer

## Inspecting a Store package

Run `flareup-host --inspect-extension /path/to/unpacked-extension` to print a JSON report for each command. The directory must contain the Store package.json. The scan reads files without launching commands. It checks literal CommonJS imports and identifies likely platform calls. Conditional code may trigger a warning, and dynamically constructed dependencies may be missed. A clean report does not establish runtime support.

At launch, the host resolves direct CommonJS dependencies from the extension's bundled node_modules, including subpath exports. It supplies React and the Raycast API, renders actions and details through React, and stores LocalStorage records under the app's extension-storage directory. These records persist across restarts and are ordinary private files, unsuitable for secrets. Missing dependencies produce a launcher message. The host does not run package installers.

### Linux command adapters

| Direct command                       | Linux behavior                                                                                                                                                                                                   |
| ------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `pbcopy` and `pbpaste`               | Use wl-clipboard on Wayland or xclip on X11. Clipboard options are unsupported.                                                                                                                                  |
| `open`                               | Pass one path or URL to xdg-open. App selection flags are unsupported.                                                                                                                                           |
| `spawn('/usr/bin/caffeinate', args)` | Request idle or suspend inhibition from org.gnome.SessionManager through python3-gi. Support timed and PID-bound sessions. Reject AC-only and disk-only requests. Ignore disk flags paired with idle or suspend. |

Adapters operate on argument vectors in the command's direct child_process imports. Shell programs, nested package imports, macOS binaries, and arbitrary AppleScript require separate support. No wrappers are added to the user's PATH. The Coffee adapter checks helper identity when translating process listings and leaves PID, user and start time checks in the extension.

### Store command bridges

SSH Manager and Color Picker check the operating system before spawning a helper. The host substitutes specific calls in memory only for reviewed command hashes in `sidecar/src/store-bridges.ts`. New builds use the original command until reviewed. Installed files stay unchanged.

- **Open Connection** sends a structured host, optional username, port and identity file or an SSH config alias to /usr/bin/ssh. It tries x-terminal-emulator, gnome-terminal and xterm in order. The launcher does not interpret AppleScript or run a shell. OpenSSH still applies the user's SSH config.
- **Pick Color** requires python3-gi. Under X11 it uses GTK 3 (gir1.2-gtk-3.0) to read one pixel on left click. Escape or another mouse button cancels. Under Wayland it requests PickColor from the desktop portal. The extension handles history, formatting and copying.

### Spotify Player on Linux

Search opens the Spotify web player in the default browser after you submit a query. For local playback, open Spotify Desktop first. For 20 reviewed Store commands, FlareUp runs local replacements using the Spotify MPRIS service and python3-gi. It never falls back to another player. The original Store dependency bundle fails to resolve React. Updating a command changes its hash and disables its replacement until review.

- Use Now Playing to see the title and artists. The view refreshes after playback actions or with Refresh Now Playing. It does not poll while hidden.
- Toggle playback, skip tracks, replay, seek by 15 seconds, adjust volume by 10 points or use presets, toggle shuffle and cycle repeat. Device support varies.
- Current Track displays the title and artist. Copy commands provide the title and artists, a Spotify link or embed markup.

The other 14 commands remain unsupported, including library, playlists, device selection, custom volume input and menu-bar controls. The Store test uses a simulated session bus and checks typed calls, the active view, clipboard output and missing-session handling.

### Verification

Run `pnpm test` for offline tests. Run `bash scripts/check-raycast-store.sh` on Linux for the additional live tests. The script uses curl, jq, sha256sum, unzip, Python 3 and the project's Node dependencies. It checks all seven archive hashes before executing their commands in temporary profiles. If a package changes, review the new archive before updating its hash. The tests run third-party code with the caller's user permissions.

Translate sends the test phrases “Good morning” and “Καλημέρα” to Google with selected-text autofill disabled. Coffee exercises timed and indefinite sessions with a simulated session manager. Verify desktop behavior separately by checking the session manager's inhibitor list before, during and after a short Coffee session. Menu-bar refresh, battery policies and macOS-specific status tools remain outside this test.

### Additional Store coverage

The tests supply synthetic clipboard text, selected text and app lists. The SSH test checks missing-terminal handling and records the arguments with a stand-in terminal. It makes no network connection. The picker tests simulate portal selection, cancellation and failure. Run `node sidecar/tests/x11-picker.cjs` with Xvfb, xauth, xsetroot and xdotool to exercise a real X11 click and Escape on an isolated display. Passing a test for a known limitation means FlareUp reported the expected failure.

| Extension              | Exercise                                                                                            | Remaining gap                                                          |
| ---------------------- | --------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------- |
| QR Code Generator      | Generate a PNG from typed, clipboard and selection input. Render the checkbox and separator fields. | Saving, link shortening and tracking options need separate checks.     |
| Color Picker           | Convert selected red, render the bundled Color Wheel and copy a picked color.                       | Cross-extension callbacks remain unsupported.                          |
| SSH Connection Manager | Save and reload a connection, check its connection string and launch a terminal.                    | Custom remote commands and macOS terminal preferences are unsupported. |
| Spotify Player         | Exercise browser search, 20 local commands and Next from Now Playing.                               | Requires a live Spotify Desktop check.                                 |
| DevUtils               | Exercise the missing-app response for all 41 commands.                                              | The commands hand work off to the separate DevUtils app.               |

## Overview

The extension compatibility layer provides Linux equivalents for macOS-specific APIs commonly used in Raycast extensions. This allows many Raycast extensions to run on FlareUp without modification.

## Features

### 1. Path Translation

Automatically translates macOS paths to Linux equivalents:

- `/Applications/` → `/usr/share/applications/`
- `/Library/` → `/usr/lib/`
- `/Users/` → `/home/`
- `~/Library/Application Support/` → `~/.local/share/`
- `~/Library/Preferences/` → `~/.config/`

### 2. AppleScript Shim

Provides Linux equivalents for common AppleScript commands:

#### Supported Patterns

- **Application Activation**: `tell application "AppName" to activate`
  - Translated to: `gtk-launch` or `xdg-open`
- **Application Quit**: `tell application "AppName" to quit`
  - Translated to: `pkill -f appname`
- **Notifications**: `display notification "message" with title "title"`
  - Translated to: `notify-send "title" "message"`
- **Volume Control**: `set volume N`
  - Translated to: `pactl set-sink-volume @DEFAULT_SINK@ N%` or `amixer set Master N%`

### 3. System Information

Provides cross-platform system information:

- Platform detection (always returns "linux")
- Architecture (x86_64, aarch64, etc.)
- Hostname
- Desktop environment (GNOME, KDE, etc.)

## Usage in Extensions

Extensions using macOS-specific APIs will automatically use the shims when running on FlareUp:

```typescript
import { runAppleScript } from '@raycast/api';

// This will work on Linux through the shim layer
await runAppleScript('display notification "Hello" with title "FlareUp"');
```

## API Reference

### Rust Backend

Located in `src-tauri/src/extension_shims.rs`:

- `PathShim::translate_path(path: &str) -> String`
- `AppleScriptShim::run_apple_script(script: &str) -> ShimResult`
- `SystemShim::get_system_info() -> HashMap<String, String>`

### Tauri Commands

- `shim_translate_path(path: String) -> String`
- `shim_run_applescript(script: String) -> ShimResult`
- `shim_get_system_info() -> HashMap<String, String>`

### TypeScript/Sidecar API

Located in `sidecar/src/api/shims.ts`:

```typescript
// Translate a macOS path to Linux equivalent
const linuxPath = await translatePath('/Applications/Safari.app');

// Run AppleScript with automatic translation
const result = await runAppleScript('tell application "Firefox" to activate');

// Get system information
const sysInfo = await getSystemInfo();
```

## Limitations

### Not Supported

1. **Complex AppleScript**: Only common patterns are supported. Complex scripts with conditionals, loops, or custom handlers will not work.

2. **Native Binaries**: Extensions that bundle macOS-specific binaries (Mach-O format) cannot be shimmed. FlareUp will detect these at install time and warn you.

3. **System-Specific Features**: Some macOS features have no Linux equivalent (e.g., specific Finder operations, macOS-only system preferences).

### Partial Support

1. **Application Launching**: Works for applications with desktop files. May not work for all applications.

2. **Volume Control**: Requires PulseAudio/PipeWire or ALSA. May not work on all audio setups.

## Extension Compatibility Heuristics

When installing extensions, FlareUp runs heuristic checks to detect potential incompatibilities:

1. **Mach-O Binary Detection**: Warns if macOS-only executable files are found in the extension
2. **AppleScript Detection**: Warns if `runAppleScript` is used
3. **Path Detection**: Warns if hardcoded macOS paths are found

Users are prompted to confirm installation if potential issues are detected.

## Testing

Run the Rust tests:

```bash
cargo test --package flareup --lib extension_shims::tests
```

## Future Enhancements

- [ ] Support for more AppleScript patterns
- [ ] Automatic path rewriting in extension code
- [ ] Extension compatibility database
- [ ] Better error messages for unsupported features
- [ ] Fallback mechanisms for common operations
