# Linux-Native Automation Engine Plan

> **Status**: Draft
> **Target Milestone**: v0.5.0
> **Priority**: High
> **Branch**: `codex/linux-automation-engine-plan` > **Owner**: TBD

## Summary

Build a Linux-first automation engine that turns FlareUp into a local-first command layer for desktop workflows. This is the feature that should move FlareUp from "Raycast-style launcher for Linux" to "Linux command center that Raycast cannot be on macOS or Windows."

The engine should let users create named workflows, bind them to triggers, compose them from safe typed actions, inspect every run, and gradually add Linux-native event sources such as downloads, clipboard changes, DBus signals, file changes, active window state, and local HTTP webhooks.

The first implementation should be practical and reliable, not a visual macro recorder. The MVP should ship a structured workflow editor, manual/hotkey/schedule triggers, sequential actions, variable substitution, confirmation gates, timeouts, and run logs.

## Product Positioning

FlareUp should become:

> A local-first command center for Linux: launcher, automation engine, AI desktop assistant, and Raycast-compatible extension host.

Raycast's extension store and AI features are strong, but Linux gives FlareUp a different advantage: direct access to shell tools, DBus, systemd, window managers, package managers, file watchers, clipboards, downloads, processes, containers, and self-hosted AI. The automation engine should turn those capabilities into reusable commands.

## Goals

- Let users build multi-step automations without writing a full script.
- Make automations discoverable from the command palette.
- Support Linux-native triggers that ordinary launchers do not expose.
- Reuse FlareUp's existing command palette, hotkeys, HUD, clipboard, downloads, process, window, and settings systems.
- Make every automation auditable with durable run logs.
- Gate risky behavior, especially shell execution and future webhook triggers.
- Keep the internal model extensible enough for AI-generated workflows later.

## Non-Goals For MVP

- No mouse recording.
- No visual node canvas.
- No cloud sync.
- No marketplace.
- No complex loops.
- No background daemon separate from the Tauri app.
- No full Raycast extension API redesign.
- No AI workflow generation in the first implementation.

## User Stories

### Power User

- I can press a hotkey to paste a template, move the active window, run a shell command, and show a HUD result.
- I can type a short trigger in the launcher and run a saved automation.
- I can disable a broken automation quickly.

### Developer

- I can run a command in a configured working directory with clipboard or selected text as input.
- I can pipe one action's output into a later action.
- I can inspect stdout, stderr, exit code, duration, and failure reason after a run.

### Linux Desktop User

- I can trigger an automation when a download finishes.
- I can build workflows around active windows, ports, processes, files, and system services.
- I can use local tools and scripts without writing wrappers every time.

### Cautious User

- I can see what an automation will do before trusting it.
- I can require confirmation for dangerous actions.
- Imported automations start disabled and untrusted.

### Future AI User

- I can ask FlareUp to draft an automation from a goal.
- I can ask why an automation failed.
- I can let AI fill in action parameters while still reviewing the result before it runs.

## Existing Systems To Reuse

- `src-tauri/src/store.rs`: common SQLite wrapper pattern for app-local data.
- `src-tauri/src/hotkey_manager.rs`: global shortcut registration and conflict model.
- `src-tauri/src/clipboard.rs` and `clipboard_history`: clipboard read/write and persisted history.
- `src-tauri/src/downloads`: latest-download lookup and download watcher.
- `src-tauri/src/process_management.rs`: process and port actions.
- `src-tauri/src/window_management.rs`: active window positioning actions.
- `src-tauri/src/system_commands.rs`: power/audio/system command primitives.
- `src-tauri/src/aliases.rs`: typed alias storage to check conflicts.
- `src-tauri/src/debug_api.rs`: debug endpoint style for MCP inspection.
- `src/lib/command-palette.svelte.ts`: command discovery and execution integration.
- `src/lib/viewManager.svelte.ts`: view registration and command routing.
- `src/lib/components/settings/*`: settings UI patterns.

## Domain Model

### Automation

An automation is a saved workflow.

```ts
type Automation = {
	id: string;
	name: string;
	description?: string;
	enabled: boolean;
	trusted: boolean;
	icon?: string;
	trigger: TriggerConfig;
	actions: AutomationAction[];
	variables: AutomationVariable[];
	failurePolicy: FailurePolicy;
	createdAt: string;
	updatedAt: string;
	lastRunAt?: string;
	lastRunStatus?: RunStatus;
};
```

### Trigger

Only one primary trigger is required for MVP. Later versions can add multiple triggers per automation.

```ts
type TriggerConfig =
	| { type: 'manual' }
	| { type: 'hotkey'; hotkey: string; modifiers: number; key: string }
	| { type: 'typed'; alias: string }
	| { type: 'schedule'; schedule: ScheduleConfig };

type ScheduleConfig =
	| { kind: 'interval'; seconds: number }
	| { kind: 'daily'; time: string }
	| { kind: 'weekly'; dayOfWeek: number; time: string };
```

### Action

Actions must be typed, validated, and serializable.

```ts
type AutomationAction =
	| { id: string; type: 'typeText'; text: string }
	| { id: string; type: 'keyCombo'; keys: string[] }
	| { id: string; type: 'delay'; milliseconds: number }
	| {
			id: string;
			type: 'shell';
			command: string;
			cwd?: string;
			timeoutMs: number;
			confirmBeforeRun: boolean;
	  }
	| { id: string; type: 'open'; target: string; targetType: 'url' | 'file' | 'folder' | 'app' }
	| { id: string; type: 'clipboardSet'; text: string }
	| { id: string; type: 'clipboardAppend'; text: string }
	| { id: string; type: 'hud'; title: string }
	| { id: string; type: 'flareupCommand'; commandId: string; args?: Record<string, unknown> }
	| { id: string; type: 'window'; command: WindowAutomationCommand }
	| { id: string; type: 'process'; command: ProcessAutomationCommand };
```

### Runtime Context

Each run gets an immutable initial context and mutable step outputs.

```ts
type AutomationRunContext = {
	automationId: string;
	runId: string;
	triggerSource: string;
	input?: string;
	clipboard?: string;
	selection?: string;
	latestDownloadPath?: string;
	date: string;
	time: string;
	stepOutputs: Record<string, StepOutput>;
};
```

### Variables

MVP variable syntax should be simple:

- `{input}`
- `{clipboard}`
- `{selection}`
- `{date}`
- `{time}`
- `{download.latest.path}`
- `{step.<actionId>.stdout}`
- `{step.<actionId>.stderr}`
- `{step.<actionId>.exitCode}`
- `{shell:<command>}`

`{shell:<command>}` should be disabled unless the automation is trusted or the action explicitly asks for confirmation.

### Failure Policy

```ts
type FailurePolicy = 'stop' | 'continue' | 'ask';
type RunStatus = 'queued' | 'running' | 'succeeded' | 'failed' | 'cancelled' | 'timedOut';
```

MVP default: `stop`.

## SQLite Design

Use an app-local SQLite database named `automations.sqlite`. Follow the `Store` pattern from `src-tauri/src/store.rs` where practical.

### `automations`

```sql
CREATE TABLE IF NOT EXISTS automations (
  id TEXT PRIMARY KEY,
  name TEXT NOT NULL,
  description TEXT,
  icon TEXT,
  enabled INTEGER NOT NULL DEFAULT 0,
  trusted INTEGER NOT NULL DEFAULT 0,
  trigger_type TEXT NOT NULL,
  trigger_config_json TEXT NOT NULL,
  actions_json TEXT NOT NULL,
  variables_json TEXT NOT NULL DEFAULT '[]',
  failure_policy TEXT NOT NULL DEFAULT 'stop',
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  last_run_at TEXT,
  last_run_status TEXT
);
```

Indexes:

```sql
CREATE INDEX IF NOT EXISTS idx_automations_enabled ON automations(enabled);
CREATE INDEX IF NOT EXISTS idx_automations_trigger_type ON automations(trigger_type);
CREATE INDEX IF NOT EXISTS idx_automations_updated ON automations(updated_at DESC);
```

### `automation_runs`

```sql
CREATE TABLE IF NOT EXISTS automation_runs (
  id TEXT PRIMARY KEY,
  automation_id TEXT NOT NULL,
  trigger_source TEXT NOT NULL,
  status TEXT NOT NULL,
  started_at TEXT NOT NULL,
  finished_at TEXT,
  duration_ms INTEGER,
  input_json TEXT,
  error_message TEXT,
  FOREIGN KEY (automation_id) REFERENCES automations(id) ON DELETE CASCADE
);
```

Indexes:

```sql
CREATE INDEX IF NOT EXISTS idx_automation_runs_automation ON automation_runs(automation_id, started_at DESC);
CREATE INDEX IF NOT EXISTS idx_automation_runs_status ON automation_runs(status);
```

### `automation_run_steps`

```sql
CREATE TABLE IF NOT EXISTS automation_run_steps (
  id TEXT PRIMARY KEY,
  run_id TEXT NOT NULL,
  action_id TEXT NOT NULL,
  action_index INTEGER NOT NULL,
  action_type TEXT NOT NULL,
  status TEXT NOT NULL,
  started_at TEXT NOT NULL,
  finished_at TEXT,
  duration_ms INTEGER,
  stdout TEXT,
  stderr TEXT,
  result_json TEXT,
  error_message TEXT,
  FOREIGN KEY (run_id) REFERENCES automation_runs(id) ON DELETE CASCADE
);
```

### `automation_schedule_state`

This table lets schedules resume cleanly after app restart.

```sql
CREATE TABLE IF NOT EXISTS automation_schedule_state (
  automation_id TEXT PRIMARY KEY,
  next_run_at TEXT NOT NULL,
  last_checked_at TEXT,
  FOREIGN KEY (automation_id) REFERENCES automations(id) ON DELETE CASCADE
);
```

## Rust Module Layout

Create `src-tauri/src/automation/`:

```text
automation/
  mod.rs
  actions.rs
  commands.rs
  engine.rs
  manager.rs
  models.rs
  schedules.rs
  triggers.rs
  variables.rs
```

### Responsibilities

- `models.rs`: serializable structs/enums shared by manager, commands, and tests.
- `manager.rs`: SQLite CRUD, migrations, import/export, run log persistence.
- `engine.rs`: run orchestration, cancellation, failure policy, context passing.
- `actions.rs`: action dispatch and individual action implementations.
- `triggers.rs`: hotkey/manual/typed trigger registration and dispatch.
- `schedules.rs`: schedule timer loop and next-run calculation.
- `variables.rs`: variable substitution and validation.
- `commands.rs`: Tauri command handlers.
- `mod.rs`: public module wiring and initialization.

## Exact Integration Points

The implementer should make these edits in this order:

1. Add `mod automation;` near the other backend modules in `src-tauri/src/lib.rs`.
2. Add `app.manage(automation::AutomationManager::new(app.handle())?);` in `run().setup(...)` after `settings::SettingsManager` and before hotkey registration.
3. Add `automation::init(app.handle().clone());` only if the module needs background schedule tasks before manager state is available; otherwise keep startup inside `AutomationManager::new`.
4. Add all automation Tauri commands to the existing `tauri::generate_handler![...]` block in `src-tauri/src/lib.rs`.
5. Add `| 'automations' | 'automation-detail' | 'automation-run-detail'` to the `View` union in `src/lib/viewManager.svelte.ts`.
6. Add `showAutomations()`, `showAutomationDetail(id)`, and `showAutomationRun(runId)` methods to `ViewManager`.
7. Add a built-in command palette item for opening the Automation view and generated items for runnable automations.
8. Add `src/lib/automations.svelte.ts` as the frontend store that calls the Tauri commands.
9. Add `src/lib/components/AutomationsView.svelte` and supporting components under `src/lib/components/automations/`.
10. Register the new view in the top-level route/component switch that renders `viewManager.currentView`.
11. Add an Automations entry under Settings only for defaults; the main builder should be its own view.

Do not change existing quicklinks, aliases, AI commands, or hotkey schemas unless the automation integration requires conflict checks. The automation MVP should use its own `automations.sqlite` database.

## Backend Lifecycle

### App Startup

1. Initialize `AutomationManager`.
2. Run migrations.
3. Load enabled automations.
4. Register hotkey triggers.
5. Register typed triggers with command palette/search integration.
6. Start schedule loop if any enabled schedule triggers exist.
7. Expose manager as Tauri state.

### Automation Save

1. Validate name is non-empty.
2. Validate trigger config.
3. Validate all actions.
4. Check conflicts for hotkeys and typed aliases.
5. Save automation.
6. If enabled, register its trigger.
7. If previously registered, unregister stale trigger first.

### Automation Run

1. Create `automation_runs` row with status `running`.
2. Resolve initial context: input, clipboard, selection, date/time, latest download.
3. Iterate actions in order.
4. For each action, create `automation_run_steps` row.
5. Resolve variables for that action.
6. Execute action with timeout.
7. Persist stdout/stderr/result/error.
8. Apply failure policy.
9. Update run status and automation `last_run_*` fields.
10. Emit UI event for run status updates.

### Cancellation

For MVP, cancellation must stop before the next action and attempt to kill any active shell child process. Non-shell actions may complete if already in progress.

## Tauri Command API

Use `camelCase` serialization for frontend payloads.

```rust
#[tauri::command]
fn automation_list(manager: State<AutomationManager>) -> Result<Vec<AutomationSummary>, String>

#[tauri::command]
fn automation_get(id: String, manager: State<AutomationManager>) -> Result<AutomationDetail, String>

#[tauri::command]
fn automation_create(input: AutomationInput, manager: State<AutomationManager>) -> Result<AutomationDetail, String>

#[tauri::command]
fn automation_update(id: String, input: AutomationInput, manager: State<AutomationManager>) -> Result<AutomationDetail, String>

#[tauri::command]
fn automation_delete(id: String, manager: State<AutomationManager>) -> Result<(), String>

#[tauri::command]
fn automation_duplicate(id: String, manager: State<AutomationManager>) -> Result<AutomationDetail, String>

#[tauri::command]
fn automation_set_enabled(id: String, enabled: bool, manager: State<AutomationManager>) -> Result<(), String>

#[tauri::command]
async fn automation_run_now(id: String, input: Option<String>, app: AppHandle, manager: State<'_, AutomationManager>) -> Result<AutomationRun, String>

#[tauri::command]
fn automation_cancel_run(run_id: String, manager: State<AutomationManager>) -> Result<(), String>

#[tauri::command]
fn automation_get_runs(automation_id: Option<String>, limit: u32, manager: State<AutomationManager>) -> Result<Vec<AutomationRunSummary>, String>

#[tauri::command]
fn automation_get_run(run_id: String, manager: State<AutomationManager>) -> Result<AutomationRunDetail, String>

#[tauri::command]
fn automation_export(ids: Vec<String>, manager: State<AutomationManager>) -> Result<String, String>

#[tauri::command]
fn automation_import(payload: String, trust: bool, manager: State<AutomationManager>) -> Result<AutomationImportResult, String>

#[tauri::command]
fn automation_validate(input: AutomationInput, manager: State<AutomationManager>) -> Result<AutomationValidationResult, String>
```

### Concrete Rust Types

These are the expected backend wire types. Names can be adjusted for idiomatic Rust, but JSON shape must remain stable.

```rust
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutomationInput {
    pub name: String,
    pub description: Option<String>,
    pub icon: Option<String>,
    pub enabled: bool,
    pub trusted: bool,
    pub trigger: TriggerConfig,
    pub actions: Vec<AutomationAction>,
    pub variables: Vec<AutomationVariable>,
    pub failure_policy: FailurePolicy,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutomationSummary {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    pub icon: Option<String>,
    pub enabled: bool,
    pub trusted: bool,
    pub trigger_type: String,
    pub trigger_summary: String,
    pub action_count: usize,
    pub last_run_at: Option<String>,
    pub last_run_status: Option<RunStatus>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutomationDetail {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    pub icon: Option<String>,
    pub enabled: bool,
    pub trusted: bool,
    pub trigger: TriggerConfig,
    pub actions: Vec<AutomationAction>,
    pub variables: Vec<AutomationVariable>,
    pub failure_policy: FailurePolicy,
    pub created_at: String,
    pub updated_at: String,
    pub last_run_at: Option<String>,
    pub last_run_status: Option<RunStatus>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutomationValidationResult {
    pub valid: bool,
    pub errors: Vec<AutomationValidationError>,
    pub warnings: Vec<AutomationValidationWarning>,
    pub risk_level: AutomationRiskLevel,
}
```

Validation errors must include a machine-readable path such as `name`, `trigger.hotkey`, or `actions[2].command` so the frontend can focus the failing field.

```rust
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutomationValidationError {
    pub path: String,
    pub message: String,
}
```

### Frontend Store Contract

Create `src/lib/automations.svelte.ts`:

```ts
export class AutomationsStore {
	automations = $state<AutomationSummary[]>([]);
	selectedAutomation = $state<AutomationDetail | null>(null);
	runs = $state<AutomationRunSummary[]>([]);
	isLoading = $state(false);
	error = $state<string | null>(null);

	loadAutomations(): Promise<void>;
	loadAutomation(id: string): Promise<void>;
	createAutomation(input: AutomationInput): Promise<AutomationDetail>;
	updateAutomation(id: string, input: AutomationInput): Promise<AutomationDetail>;
	deleteAutomation(id: string): Promise<void>;
	duplicateAutomation(id: string): Promise<AutomationDetail>;
	setEnabled(id: string, enabled: boolean): Promise<void>;
	runNow(id: string, input?: string): Promise<AutomationRun>;
	loadRuns(automationId?: string): Promise<void>;
	validate(input: AutomationInput): Promise<AutomationValidationResult>;
}
```

## Trigger Design

### Manual Trigger

Manual automations appear in command palette results as `automation:<id>`. Selecting the result calls `automation_run_now`.

Implementation detail:

- Add a new command palette item type `automation`.
- Use `AutomationSummary` as item data.
- Item id format: `automation:${id}`.
- Accessory text: `Automation`.
- `Enter` calls `automation_run_now({ id })`.
- Action menu entries: `Run`, `Edit Automation`, `Duplicate Automation`, `Disable/Enable`, `View Run History`.

### Hotkey Trigger

Reuse parsing and conflict checks from `HotkeyManager`. The automation engine can either:

- Store automation hotkeys in `automations.sqlite` and register them directly with `tauri_plugin_global_shortcut`.
- Or integrate them into the existing `hotkeys` table as command ids like `automation:<id>`.

Recommended MVP: integrate with existing `HotkeyManager` command ids so hotkeys remain visible in one settings surface.

Implementation detail:

- Save a hotkey command id as `automation:<automation_id>`.
- When the hotkey manager emits `execute-command`, route that command id to automation execution.
- Do not duplicate an enabled automation hotkey if the automation already has an existing registered hotkey.
- On automation delete, remove the corresponding hotkey entry.

### Typed Trigger

Typed triggers should behave like aliases but target automation ids. Conflict checks must compare against:

- Existing command aliases.
- Existing typed automation triggers.
- Reserved command palette keywords.

Execution should only fire when the search query exactly matches the typed trigger and the selected intent is the automation.

Implementation detail:

- Store the typed trigger in `trigger_config_json`, not in the aliases table.
- During command palette item construction, attach the trigger as `alias`/accessory display.
- If query exactly equals a typed trigger, rank that automation first.
- Still require `Enter` to run in MVP.

### Schedule Trigger

Use a Tauri async task loop:

- On startup, calculate next run for enabled schedule automations.
- Sleep until the nearest `next_run_at`.
- Run due automations.
- Recalculate next run.
- On automation update, signal the schedule loop to refresh.

MVP schedule precision can be minute-level.

### Future Triggers

Keep the trigger enum open for:

- Clipboard changed.
- Download completed.
- File watcher event.
- Active app/window changed.
- DBus signal.
- Local webhook.
- Systemd unit state changed.
- Network state changed.

## Action Design

### `typeText`

Use the existing input/simulation path where possible. It should type resolved text into the active app. Required fields:

- `text`

Failure cases:

- No input backend available.
- Text is empty and action disallows empty.

### `keyCombo`

Use existing key simulation primitives where possible. Required fields:

- `keys`

Validation:

- Reject unsupported key names.
- Normalize aliases like `ctrl`, `control`, `cmd`, `super`.

### `delay`

Use async sleep. Required fields:

- `milliseconds`

Validation:

- Minimum `0`.
- Maximum default `300000` ms.

### `shell`

Run via `tokio::process::Command`, not a blocking process call. Required fields:

- `command`
- `timeoutMs`
- optional `cwd`
- optional `env`
- `confirmBeforeRun`

MVP shell execution can use `bash -lc` for parity with user expectations, but it must be clearly labeled as shell execution in the UI.

Capture:

- stdout
- stderr
- exit code
- duration

Safety:

- Default timeout: 30 seconds.
- Maximum timeout: 10 minutes unless changed in advanced settings.
- Destructive command heuristic warns on patterns like `rm -rf`, `mkfs`, `dd`, `shutdown`, `reboot`, `:(){`, `chmod -R 777 /`, and writes outside `$HOME`.

Implementation detail:

- Use `tokio::process::Command::new("bash").arg("-lc").arg(resolved_command)`.
- Pipe stdout and stderr.
- Use `tokio::time::timeout`.
- If timeout fires, kill the child and mark the step `timedOut`.
- Truncate stdout/stderr to 64 KiB each before storing.

### `open`

Use existing app/file open logic:

- URLs through opener.
- Files/folders through platform opener.
- Apps through installed app launch command.

### `clipboardSet` and `clipboardAppend`

Use existing clipboard commands. Append should read current clipboard first and write combined content.

### `hud`

Use `show_hud` with resolved title text.

### `flareupCommand`

Invoke an internal command by id. MVP should support a curated allowlist first:

- `builtin:open-latest-download`
- `builtin:copy-latest-download`
- window snap commands
- process manager commands where arguments are explicit
- quicklinks by id

Avoid allowing arbitrary Tauri command invocation in MVP.

### `window`

Expose active-window commands already in `window_management.rs`:

- left half
- right half
- top half
- bottom half
- center
- maximize
- almost maximize
- quarters

### `process`

Expose explicit safe process actions:

- kill process by pid with confirmation default on
- kill process on port with confirmation default on

## Variable Resolution

Variable substitution must run before each action, not just once at run start, so later steps can use earlier outputs.

Resolution order:

1. Static run context: `{input}`, `{date}`, `{time}`.
2. Dynamic app context: `{clipboard}`, `{selection}`, `{download.latest.path}`.
3. Step outputs: `{step.<actionId>.stdout}`.
4. Shell variables: `{shell:<command>}` if allowed.

Missing variables:

- Default to validation error for required action fields.
- Optional fields may resolve to empty string.

Escaping:

- Literal braces should be written as `{{` and `}}`.

Validation:

- Editor should show unresolved variables before saving.
- Runtime should fail the step with a clear message if a required variable cannot resolve.

## Safety Model

### Trust States

- New local automation: untrusted until first save, then trusted only if it has no risky actions.
- Imported automation: always untrusted and disabled by default.
- Edited automation: trust is preserved unless risky fields change.
- AI-generated automation: untrusted and disabled by default.

### Risky Actions

Risky actions include:

- Shell execution.
- Process killing.
- Future webhook exposure.
- File deletion or overwrite.
- Window/input automation that types into the active app.

### Confirmation

Each risky action can require confirmation. An automation-level setting can allow "confirm once per run" instead of per action.

### Logging

Every run logs:

- Trigger source.
- Resolved action type.
- Start/end timestamps.
- Status.
- Error messages.
- Shell stdout/stderr.
- Confirmation decisions.

Secrets should be redacted from logs when they come from variables marked sensitive.

## Frontend Plan

### New View

Add a new `automations` view to `viewManager`.

Layout:

- Left panel: automation list, search, enabled filter, failed filter.
- Main panel: selected automation summary or editor.
- Right/secondary panel or tab: run history and step details.

Initial component split:

```text
src/lib/components/AutomationsView.svelte
src/lib/components/automations/AutomationList.svelte
src/lib/components/automations/AutomationEditor.svelte
src/lib/components/automations/AutomationTriggerEditor.svelte
src/lib/components/automations/AutomationActionList.svelte
src/lib/components/automations/AutomationActionEditor.svelte
src/lib/components/automations/AutomationRunHistory.svelte
src/lib/components/automations/VariablePicker.svelte
```

Keep the first implementation functional and form-based. Do not build a draggable canvas.

### List View

Each row should show:

- Icon.
- Name.
- Trigger summary.
- Enabled toggle.
- Last run status.
- Last run time.
- Run button.

### Editor

Sections:

- Basics: name, description, icon, enabled.
- Trigger: manual/hotkey/typed/schedule controls.
- Inputs: optional user input prompt.
- Actions: ordered action list.
- Safety: trust state, confirmation behavior, timeout defaults.
- Run history: recent runs.

### Action Builder

Use structured forms, not raw JSON:

- Select action type.
- Show only fields for selected action type.
- Validate fields inline.
- Support reorder, duplicate, delete.
- Show variable picker near text fields.

### Variable Picker

Button next to text inputs that inserts:

- Clipboard.
- Selection.
- Date/time.
- Latest download path.
- Previous step output.
- Manual input.

### Run History UI

Run detail should show:

- Overall status.
- Trigger source.
- Duration.
- Step list.
- stdout/stderr expandable blocks.
- Error message and failed action.

### Command Palette Integration

Add automations to command palette results with:

- Type/accessory: `Automation`.
- Alias/trigger display.
- Last run status if available.
- Enter runs automation.
- Action menu options: edit, duplicate, disable, view runs.

## Settings

Add an Automation section under Settings or a dedicated Automation view link.

Settings:

- Enable automation engine.
- Default shell timeout.
- Maximum shell timeout.
- Confirm shell actions by default.
- Confirm process actions by default.
- Keep run logs for N days.
- Enable schedule triggers.
- Enable typed triggers.
- Enable future local webhooks.

## Import And Export

Export format should be JSON with schema version.

```json
{
	"schemaVersion": 1,
	"exportedAt": "2026-05-16T00:00:00Z",
	"source": "flareup",
	"automations": []
}
```

Import behavior:

- Validate schema version.
- Assign new ids unless user explicitly chooses overwrite.
- Imported automations are disabled by default.
- Imported automations are untrusted by default.
- Show a risk summary before import.

## MCP And Debug API

Add debug endpoints:

- `GET /api/debug/automations`
- `GET /api/debug/automations/:id`
- `GET /api/debug/automation-runs?automation_id=&limit=`
- `GET /api/debug/automation-runs/:run_id`

MCP tools:

- `flareup_list_automations`
- `flareup_get_automation`
- `flareup_get_automation_runs`
- `flareup_get_automation_run`
- `flareup_validate_automation`

Do not add an MCP tool that runs automations until there is an explicit safety confirmation model.

## Milestones

### Milestone 1: Data Model And Manual Runs

- Add Rust automation module and SQLite schema.
- Add CRUD Tauri commands.
- Add manual trigger.
- Add actions: delay, HUD, clipboard set, shell.
- Add run log persistence.
- Add command palette result for manual automations.

Acceptance:

- Create automation from backend command.
- Run it manually.
- See run and step logs.
- Failed shell command logs stderr and does not crash app.

Implementation checklist:

- Add `automation::models` with serde types and validation enums.
- Add `automation::manager` with SQLite schema creation and CRUD.
- Add `automation::variables` with substitution tests.
- Add `automation::actions` for `delay`, `hud`, `clipboardSet`, and `shell`.
- Add `automation::engine` with sequential run execution.
- Add `automation::commands` and wire commands into `lib.rs`.
- Add unit tests for manager, variable resolver, and action execution.

### Milestone 2: Automation UI

- Add automation list view.
- Add editor for basics, manual trigger, and MVP actions.
- Add run history UI.
- Add import/export buttons.

Acceptance:

- User can create, edit, enable, run, duplicate, and delete from UI.
- User can inspect failed runs.
- `pnpm check` and relevant component tests pass.

Implementation checklist:

- Add frontend type definitions matching Rust JSON.
- Add `automations.svelte.ts` store.
- Add `AutomationsView.svelte` shell and list.
- Add editor for manual trigger and actions from Milestone 1.
- Add run history panel.
- Add command palette item to open Automations view.
- Add component tests for list, editor validation, and action builder.

### Milestone 3: Hotkey And Typed Triggers

- Integrate automation hotkeys with existing hotkey manager.
- Add typed trigger conflict checks against aliases.
- Add command palette support for typed triggers.

Acceptance:

- Hotkey automation runs while FlareUp is in background.
- Typed trigger runs only on exact match.
- Conflicts block save with actionable error text.

Implementation checklist:

- Add hotkey trigger validation using existing hotkey conflict command/manager logic.
- Register `automation:<id>` command ids with existing hotkey manager.
- Route emitted `execute-command` values beginning with `automation:` into `automation_run_now`.
- Add typed trigger ranking in command palette.
- Add conflict checks against aliases and other typed automation triggers.

### Milestone 4: Scheduling

- Add schedule trigger type.
- Add schedule loop and persisted next-run state.
- Add schedule settings and UI controls.

Acceptance:

- Daily and interval schedules run.
- Schedules survive app restart.
- Disabled schedules do not run.

Implementation checklist:

- Add schedule state table.
- Add next-run calculator with deterministic unit tests.
- Add async scheduler loop.
- Add refresh signal when automations change.
- Add interval/daily/weekly editor controls.

### Milestone 5: Linux Context Actions

- Add latest download variable and open/copy latest download action.
- Add window actions.
- Add process/port actions with confirmation.
- Add selected text and active window context where supported.

Acceptance:

- User can build a "latest download" workflow.
- User can build a "snap active window and show HUD" workflow.
- Process-kill actions require confirmation by default.

Implementation checklist:

- Add latest-download variable resolver using `downloads_get_latest` equivalent backend logic.
- Add `openLatestDownload` and `copyLatestDownload` as explicit action variants or curated `flareupCommand` mappings.
- Add window action variants backed by `snap_active_window`.
- Add process action variants backed by process management commands.
- Add confirmation UI before risky actions.

## Test Plan

### Rust Unit Tests

- Automation validation rejects empty names, missing actions, invalid triggers, and unknown action types.
- Variable resolver handles known variables, missing required variables, escaping, and step outputs.
- Shell command action records stdout, stderr, exit code, timeout, and failure.
- Failure policy stops on failed action by default.
- Import assigns new ids and disables imported automations.
- Schedule next-run calculation handles interval, daily, and weekly configs.

### Rust Integration Tests

- Manual run creates one run row and matching step rows.
- Updating enabled automation refreshes trigger registration.
- Deleting automation removes run state through cascade or explicit cleanup.
- Hotkey conflict detection rejects an existing shortcut.

### Frontend Tests

- Automation list renders empty/loading/error states.
- Editor validates name, trigger, and action fields.
- Action builder adds, duplicates, reorders, and deletes actions.
- Variable picker inserts tokens into active field.
- Run history renders success and failure details.
- Import preview shows trust and disabled-by-default behavior.

### Manual QA

- Create a manual automation: set clipboard, show HUD.
- Create a hotkey automation: type text into a text editor.
- Create a shell automation: run `pwd`, show output in HUD.
- Create a failing shell automation and inspect stderr.
- Create a scheduled automation with a short interval.
- Create typed trigger and verify alias conflict behavior.
- Import/export an automation and confirm imported one starts disabled.

## Open Questions

These decisions are locked for implementation:

- Automation hotkeys use existing `HotkeyManager` command ids with `automation:<id>`.
- Shell actions run through `bash -lc` with explicit UI labeling, timeout, logging, and confirmation gates.
- Typed triggers require `Enter`; they do not auto-run on exact text entry.
- Run logs store stdout/stderr capped at 64 KiB per stream per step.
- Imported automations always get new ids, are disabled by default, and are untrusted by default.
- MVP uses one trigger per automation.
- MVP uses sequential execution only.

Remaining product questions for later milestones:

- Whether to add a visual workflow canvas after the form builder is stable.
- Whether to support a marketplace or signed automation packs.
- Whether local webhook triggers should be enabled by default or require an explicit settings toggle.

## Implementation Notes

- Prefer string ids using UUIDs for automations and runs.
- Use `serde_json` for action and trigger payloads.
- Keep all action structs versionable with explicit `type` fields.
- Avoid arbitrary internal Tauri command execution from `flareupCommand`.
- Keep run execution async so shell commands do not block the UI.
- Emit frontend events for run status updates rather than polling only.
- Add migrations with explicit column existence checks, following recent downloads/snippets patterns.
- Keep dangerous action heuristics advisory; confirmation and trust state are the real safety boundary.

## Acceptance Criteria For MVP Release

- Users can create and run manual, hotkey, typed, and scheduled automations.
- Users can compose at least five action types: shell, clipboard, HUD, delay, open.
- Users can use variables in text fields and see validation errors for missing required variables.
- Every run creates a durable, inspectable log.
- Failed actions do not crash FlareUp.
- Imported automations are disabled and untrusted by default.
- `pnpm check`, relevant frontend tests, `cargo check`, and automation Rust tests pass.

## Handoff Checklist For Coding Agent

Before coding:

- Read this document fully.
- Inspect `src-tauri/src/store.rs`, `hotkey_manager.rs`, `downloads/mod.rs`, `window_management.rs`, `process_management.rs`, `src/lib/viewManager.svelte.ts`, and `src/lib/command-palette.svelte.ts`.
- Confirm the app still compiles on the starting branch with `cargo check` and `pnpm check`.

While coding:

- Implement milestones in order.
- Keep each milestone in its own commit if possible.
- Add tests with each milestone.
- Do not introduce a visual canvas.
- Do not add arbitrary Tauri command invocation.
- Do not include AI generation in MVP.
- Keep imported automations disabled/untrusted.

Before opening PR:

- Run `cargo check`.
- Run automation-specific Rust tests.
- Run `pnpm check`.
- Run relevant frontend tests.
- Manually test one manual automation, one shell failure, one hotkey automation, and one schedule automation.
- Include screenshots or notes for the Automation view and run history.
