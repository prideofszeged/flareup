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

In the VoiceDesk build with **Settings → Privacy → Flare voice bindings**, add the exact ID from Flare next to each phrase. The corresponding optional VoiceDesk configuration looks like this. Replace the examples with your approved IDs.

```toml
[flare_bindings]
"open firefox" = "desktop:firefox_firefox.desktop"
"run workflow morning" = "automation:run:example-morning-id"
```

- Try **Open Firefox** in dry run first. VoiceDesk checks for existing windows before requesting a new launch. A dispatched launch still needs a window check.
- For a first workflow test, save a trusted, enabled workflow with one fixed message. Approve it in Flare, then use its ID for the morning binding. Say **Start workflow morning** or **Run my workflow morning**. Check the name and ID before confirming. VoiceDesk rechecks the entry and polls the run receipt.
- Use **List workflows** to see eligible entries. Unbound names require an exact match and a numbered choice when ambiguous. An explicit binding that no longer resolves cannot switch to another workflow with the same name.
- Both editable starters are for use inside Flare. Folder and URL opens, download variables and clipboard writes are outside the v1 approval policy.

[The shared Python client](../scripts/voicedesk_flare.py) sends fixed arguments through the VoiceDesk runner. A dry run sends no request. Lock and cancellation checks still apply. For an uncertain result, inspect Flare history before retrying. A cancellation after dispatch may leave a run in progress.

The package check in `scripts/check-local-commands.py` exercises this client against the installed CLI with a disposable profile, session bus and virtual display. Speech recognition and desktop window observation are separate VoiceDesk checks.
