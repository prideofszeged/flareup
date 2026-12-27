# Flare local commands

A client invokes the installed `flare` CLI while the desktop launcher is running. The CLI sends one request to Flare and prints one JSON result. It does not start the GUI or guess a command from free text.

## First use

In **Settings → Automations → Local Commands**, enable local commands and approve an application or workflow. Copy the exact ID. The switch defaults to off. Approval permits **any process running as the same Linux user** to request that action. It does not identify the calling app as VoiceDesk. Revoke individual entries or disable local commands to block new requests.

```sh
flare command list
flare command describe desktop:firefox_firefox.desktop
flare command run desktop:firefox_firefox.desktop
```

The Firefox Snap ID above is an example. Use the ID from your own list. For workflows, use `flare command run automation:run:ID` and poll `flare command status RUN_ID` with the returned run ID. There is no CLI command to edit approvals, supply arguments, run a shell, fetch step output or examine unrelated history.

## Version 1

| Operation       | Successful data                                                                                     |
| --------------- | --------------------------------------------------------------------------------------------------- |
| `list`          | `commands` array of approved IDs, names and kinds                                                   |
| `describe ID`   | One entry with `id`, `name`, and `kind` (`application` or `workflow`)                               |
| `run ID`        | Application `dispatched`, or workflow `accepted` plus `runId`                                       |
| `status RUN_ID` | Command ID, run ID and status. Typical states are `running`, `succeeded`, `cancelled` and `failed`. |

```json
{
	"version": 1,
	"ok": true,
	"data": { "id": "desktop:firefox_firefox.desktop", "status": "dispatched" }
}
```

```json
{ "version": 1, "ok": false, "error": "not_approved" }
```

Exit 0 indicates a successful request. Exit 1 reports a transport or dispatch error. Usage errors use the normal CLI parser and exit 2. Check the protocol version and response type before acting. A dispatch receipt establishes that the desktop accepted a request. Confirm window appearance separately. A workflow receipt means it started. Poll its status to confirm completion.

- `disabled` or `not_approved` means to check Flare settings. An edited workflow or replaced desktop entry requires fresh approval.
- `service_unavailable`, `runtime_unavailable` or `peer_denied` means to check the running desktop session. The socket is under the private `XDG_RUNTIME_DIR`. Both ends check the effective user. There is no network listener for these commands.
- Treat a timeout, disconnect or malformed reply as an unknown outcome. Never automatically repeat a launch or run.
- `launch_failed`, `run_rejected` and `run_unavailable` indicate a launch, execution or status problem. Check Flare directly.

## Workflow limits

Only enabled, trusted, saved workflows consisting of fixed HUD messages, delays and desktop-ID app opens are eligible. The engine must be enabled. Approving a workflow approves its fixed steps. Flare records the desktop entries it uses and checks them again at launch, including after a delay. A changed entry invalidates the workflow approval. The workflow approval does not grant separate access to those apps. Command runs are unattended. If any step requires confirmation, the run fails before executing the first step and history identifies the blocked step. For example, **Also confirm trusted desktop app launches** prevents a workflow that opens an app from running unattended. Check the receipt with `status` to see the final outcome.

Placeholders, shell commands, arbitrary executables, file operations, key injection, process control, nested commands and custom variables are excluded. Command runs skip clipboard and selection capture. A disabled trigger can still be tested manually in the editor.

## VoiceDesk client

Keep the exact phrase-to-ID mapping in VoiceDesk. Use its existing lock, cancellation and dry-run guards. Pass a fixed argument vector to its runner, for example `ctx.runner.run(["flare", "command", "run", approved_id], timeout=8)`. Never derive the ID by splicing in transcript text. Do not fall back to another launcher on an uncertain result. For dry run, show the mapped action locally without invoking `run`. Keep existing window detection for an already running application.

[The reference adapter](../scripts/voicedesk_flare.py) accepts a guarded runner, a phrase and a local map. For example, with an approved Firefox ID:

```python
bindings = {"open firefox": "desktop:firefox_firefox.desktop"}
outcome = dispatch(ctx.runner, phrase, bindings)
```

It rejects unmatched or ambiguous phrases, honors dry runs and reports an uncertain result without retrying. Wiring the adapter into the separate VoiceDesk application is a follow-up. The package check in `scripts/check-local-commands.py` uses a disposable profile, session bus and virtual display. It exercises the installed CLI with a harmless desktop entry and workflows that exercise delays and changes to a desktop entry.
