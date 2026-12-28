<script lang="ts">
	import { onMount, tick } from 'svelte';
	import { listen } from '@tauri-apps/api/event';
	import { writeText } from '@tauri-apps/plugin-clipboard-manager';
	import { appsStore } from '$lib/apps.svelte';
	import { appLabel } from '$lib/app-identity';
	import { settingsStore } from '$lib/settings.svelte';
	import {
		automationsStore,
		type Automation,
		type AutomationAction,
		type AutomationInput,
		type AutomationRun,
		type AutomationRunSummary,
		type AutomationSummary,
		type AutomationPreviewResult,
		type AutomationValidationResult,
		automationToInput
	} from '$lib/automations.svelte';

	type Props = {
		onBack: () => void;
		onChanged?: () => void;
		initialAutomationId?: string | null;
		initialRunId?: string | null;
	};

	type TriggerKind =
		| 'manual'
		| 'hotkey'
		| 'typed'
		| 'schedule-interval'
		| 'schedule-daily'
		| 'schedule-weekly';
	type ActionKind =
		| 'typeText'
		| 'keyCombo'
		| 'delay'
		| 'shell'
		| 'open'
		| 'clipboardSet'
		| 'clipboardAppend'
		| 'hud'
		| 'flareCommand'
		| 'window'
		| 'process'
		| 'raw';

	type EditableAction = {
		id: string;
		kind: ActionKind;
		text: string;
		keysCsv: string;
		milliseconds: number;
		command: string;
		cwd: string;
		timeoutMs: number;
		confirmBeforeRun: boolean;
		target: string;
		targetType: 'url' | 'file' | 'folder' | 'app';
		hudTitle: string;
		flareCommandId: string;
		flareArgsJson: string;
		windowCommand: 'snapActiveWindow';
		processMode: 'pid' | 'port';
		processPid: number;
		processPort: number;
		rawJson: string;
	};

	let { onBack, onChanged, initialAutomationId = null, initialRunId = null }: Props = $props();

	let searchText = $state('');
	let filterEnabledOnly = $state(false);
	let filterFailedOnly = $state(false);
	let selectedId = $state<string | null>(null);
	let selectedAutomation = $state<Automation | null>(null);
	let isCreating = $state(false);
	let isSaving = $state(false);
	let isRunning = $state(false);
	let showRunChoices = $state(false);
	let savedFingerprint = $state('');
	let localError = $state<string | null>(null);
	let statusMessage = $state<string | null>(null);
	let rootEl = $state<HTMLElement | null>(null);
	let searchInputEl = $state<HTMLInputElement | null>(null);
	let nameInputEl = $state<HTMLInputElement | null>(null);
	let lastFocusedEl = $state<HTMLElement | null>(null);

	let name = $state('');
	let description = $state('');
	let icon = $state('');
	let enabled = $state(false);
	let trusted = $state(false);
	let failurePolicy = $state<'stop' | 'continue' | 'ask'>('stop');

	let triggerKind = $state<TriggerKind>('manual');
	let hotkeyDisplay = $state('Ctrl+Alt+A');
	let hotkeyModifiers = $state(3);
	let hotkeyKey = $state('KeyA');
	let typedAlias = $state('');
	let scheduleIntervalSeconds = $state(300);
	let scheduleDailyTime = $state('09:00');
	let scheduleWeeklyDay = $state(0);
	let scheduleWeeklyTime = $state('09:00');

	let actions = $state<EditableAction[]>([]);
	let variablesJson = $state('[]');
	let showAdvancedJson = $state(false);

	let validationResult = $state<AutomationValidationResult | null>(null);
	let previewResult = $state<AutomationPreviewResult | null>(null);
	let previewError = $state<string | null>(null);
	let previewBusy = $state(false);
	let previewPanel: HTMLElement;
	let previewOrigin: HTMLElement | null = null;
	let sampleInput = $state('');
	let sampleClipboard = $state('');
	let sampleSelection = $state('');
	let sampleLatestDownloadPath = $state('');
	function resetSamples() {
		sampleInput = '';
		sampleClipboard = '';
		sampleSelection = '';
		sampleLatestDownloadPath = '';
	}
	let previewRequestId = 0;
	let observedPreviewFingerprint = '';
	let observedExecutionFingerprint = '';
	let savedExecutionFingerprint = $state('');
	const trustNeedsSave = $derived(
		!!selectedAutomation && savedExecutionFingerprint !== executionFingerprint()
	);
	let showImportExport = $state(false);
	let importExportJson = $state('');
	let showStarterPicker = $state(false);
	let starterSelectEl = $state<HTMLSelectElement | null>(null);
	let starterDialogEl = $state<HTMLDialogElement | null>(null);
	let starterOrigin: HTMLElement | null = null;
	let starterKind = $state<'project' | 'download'>('project');
	let starterFolder = $state('');
	let starterUrl = $state('');
	let starterShortcut = $state(false);
	let starterError = $state<string | null>(null);
	let confirmReplaceDraft = $state(false);
	let newDraftBaseline = $state<string | null>(null);

	$effect(() => {
		if (showStarterPicker) {
			void tick().then(() => {
				const dialog = starterDialogEl;
				if (!dialog) return;
				if (!dialog.open) {
					if (typeof dialog.showModal === 'function') {
						try {
							dialog.showModal();
						} catch {
							dialog.setAttribute('open', '');
						}
					} else {
						dialog.setAttribute('open', '');
					}
				}
				starterSelectEl?.focus();
			});
		}
	});

	let runs = $state<AutomationRunSummary[]>([]);
	let selectedRun = $state<AutomationRun | null>(null);
	let isLoadingRuns = $state(false);
	let runError = $state<string | null>(null);
	const quickVariableTokens = [
		'{input}',
		'{clipboard}',
		'{selection}',
		'{date}',
		'{time}',
		'{download.latest.path}'
	] as const;

	function executionFingerprint(): string {
		return JSON.stringify({
			failurePolicy,
			triggerKind,
			hotkeyDisplay,
			hotkeyModifiers,
			hotkeyKey,
			typedAlias,
			scheduleIntervalSeconds,
			scheduleDailyTime,
			scheduleWeeklyDay,
			scheduleWeeklyTime,
			actions,
			variablesJson
		});
	}

	function draftFingerprint(): string {
		return JSON.stringify([name, description, icon, enabled, trusted, executionFingerprint()]);
	}

	const isDraftDirty = $derived(
		isCreating
			? draftFingerprint() !== newDraftBaseline
			: !!selectedAutomation && draftFingerprint() !== savedFingerprint
	);
	const previewFingerprint = $derived(
		JSON.stringify([
			selectedId,
			draftFingerprint(),
			sampleInput,
			sampleClipboard,
			sampleSelection,
			sampleLatestDownloadPath
		])
	);

	$effect(() => {
		const current = previewFingerprint;
		if (observedPreviewFingerprint && current !== observedPreviewFingerprint) {
			previewResult = null;
			previewError = null;
			previewBusy = false;
			previewRequestId += 1;
		}
		observedPreviewFingerprint = current;
	});

	$effect(() => {
		const current = executionFingerprint();
		if (observedExecutionFingerprint && current !== observedExecutionFingerprint && trusted) {
			trusted = false;
			statusMessage =
				'Editing this workflow cleared trust. Save your changes, then review and approve the saved workflow.';
		}
		observedExecutionFingerprint = current;
	});

	const selectedSummary = $derived(
		automationsStore.automations.find((item) => item.id === selectedId)
	);
	let retrying = $state(false);

	async function retryTrigger(item: AutomationSummary) {
		if (retrying) return;
		clearMessages();
		retrying = true;
		try {
			await automationsStore.retryTrigger(item.id, item.updatedAt);
			statusMessage = `Trigger restored for "${item.name}"`;
		} catch (error) {
			localError = error instanceof Error ? error.message : String(error);
		} finally {
			await refreshList();
			retrying = false;
		}
	}

	function bounded(value: string | null | undefined, limit = 500): string | null {
		if (!value) return null;
		const redacted = value
			.replace(/\b(bearer\s+)[A-Za-z0-9._~+/-]+=*/gi, '$1[redacted]')
			.replace(
				/(["']?\b(?:[a-z0-9]+[_-])*(?:password|passwd|(?:access|refresh|auth)?token|secret(?:[_-]?(?:access[_-]?)?key)?|api[_-]?key)["']?\s*[:=]\s*)("(?:\\[\s\S]|[^"\\])*(?:"|$)|'(?:\\[\s\S]|[^'\\])*(?:'|$)|[^\s,;&}]+)/gi,
				(_, key: string, raw: string) => {
					const quote = raw[0] === '"' || raw[0] === "'" ? raw[0] : '';
					return key + quote + '[redacted]' + quote;
				}
			);
		return redacted.length > limit ? `${redacted.slice(0, limit)}…` : redacted;
	}

	function triggerSourceLabel(source: string): string {
		const labels: Record<string, string> = {
			manual: 'Manual',
			typed: 'Typed alias',
			hotkey: 'Hotkey',
			schedule: 'Schedule',
			command: 'Command'
		};
		return labels[source] ?? 'Other';
	}

	type AutomationRunStatusEvent = {
		automationId: string;
		runId: string;
		status: string;
		errorMessage?: string | null;
	};

	const filteredAutomations = $derived.by(() => {
		const term = searchText.trim().toLowerCase();
		return automationsStore.automations.filter((automation) => {
			if (filterEnabledOnly && !automation.enabled) return false;
			if (
				filterFailedOnly &&
				automation.lastRunStatus !== 'failed' &&
				automation.lastRunStatus !== 'timedOut' &&
				automation.lastRunStatus !== 'cancelled'
			) {
				return false;
			}
			if (!term) return true;
			const nameMatches = automation.name.toLowerCase().includes(term);
			const descMatches = (automation.description ?? '').toLowerCase().includes(term);
			const triggerMatches = automation.triggerSummary.toLowerCase().includes(term);
			return nameMatches || descMatches || triggerMatches;
		});
	});

	function defaultAction(kind: ActionKind, id: string): EditableAction {
		const defaultShellTimeout = Math.max(
			1,
			settingsStore.settings.automationDefaultShellTimeoutMs || 30000
		);
		return {
			id,
			kind,
			text: kind === 'hud' ? 'Automation executed' : '',
			keysCsv: 'Ctrl+Shift+V',
			milliseconds: 300,
			command: '',
			cwd: '',
			timeoutMs: defaultShellTimeout,
			confirmBeforeRun: true,
			target: '',
			targetType: 'url',
			hudTitle: 'Done',
			flareCommandId: 'builtin:copy-latest-download',
			flareArgsJson: '{}',
			windowCommand: 'snapActiveWindow',
			processMode: 'pid',
			processPid: 0,
			processPort: 3000,
			rawJson: '{}'
		};
	}

	function formatDate(date: string | null): string {
		if (!date) return 'Never';
		try {
			return new Date(date).toLocaleString();
		} catch {
			return date;
		}
	}

	function statusChip(status: string | null): string {
		if (!status) return 'Unknown';
		return status;
	}

	function clearMessages() {
		localError = null;
		statusMessage = null;
	}

	function createActionId(): string {
		return `step-${crypto.randomUUID()}`;
	}

	function rememberFocusedElement(target: EventTarget | null) {
		if (!(target instanceof HTMLElement) || !rootEl?.contains(target)) return;
		lastFocusedEl = target;
	}

	async function restoreFocus() {
		await tick();
		const activeElement = document.activeElement;
		if (activeElement instanceof HTMLElement && rootEl?.contains(activeElement)) return;

		const fallback = lastFocusedEl?.isConnected ? lastFocusedEl : searchInputEl;
		fallback?.focus();
	}

	function parseTrigger(trigger: unknown) {
		triggerKind = 'manual';
		hotkeyDisplay = 'Ctrl+Alt+A';
		hotkeyModifiers = 3;
		hotkeyKey = 'KeyA';
		typedAlias = '';
		scheduleIntervalSeconds = 300;
		scheduleDailyTime = '09:00';
		scheduleWeeklyDay = 0;
		scheduleWeeklyTime = '09:00';

		if (trigger === 'manual') {
			triggerKind = 'manual';
			return;
		}
		if (typeof trigger !== 'object' || !trigger) return;

		const value = trigger as Record<string, unknown>;
		if (typeof value.hotkey === 'object' && value.hotkey) {
			const hotkey = value.hotkey as Record<string, unknown>;
			triggerKind = 'hotkey';
			hotkeyDisplay = String(hotkey.hotkey ?? 'Ctrl+Alt+A');
			hotkeyModifiers = Number(hotkey.modifiers ?? 3);
			hotkeyKey = String(hotkey.key ?? 'KeyA');
			return;
		}
		if (typeof value.typed === 'object' && value.typed) {
			const typed = value.typed as Record<string, unknown>;
			triggerKind = 'typed';
			typedAlias = String(typed.alias ?? '');
			return;
		}
		if (typeof value.schedule === 'object' && value.schedule) {
			// Rust serializes TriggerConfig::Schedule with its own schedule field.
			// Also accept the older flat editor shape when opening a draft.
			const outer = value.schedule as Record<string, unknown>;
			const schedule = (outer.schedule ?? outer) as Record<string, unknown>;
			if (typeof schedule.interval === 'object' && schedule.interval) {
				triggerKind = 'schedule-interval';
				scheduleIntervalSeconds = Number(
					((schedule.interval as Record<string, unknown>).seconds ?? 300) as number
				);
				return;
			}
			if (typeof schedule.daily === 'object' && schedule.daily) {
				triggerKind = 'schedule-daily';
				scheduleDailyTime = String(
					((schedule.daily as Record<string, unknown>).time ?? '09:00') as string
				);
				return;
			}
			if (typeof schedule.weekly === 'object' && schedule.weekly) {
				triggerKind = 'schedule-weekly';
				scheduleWeeklyDay = Number(
					((schedule.weekly as Record<string, unknown>).dayOfWeek ?? 0) as number
				);
				scheduleWeeklyTime = String(
					((schedule.weekly as Record<string, unknown>).time ?? '09:00') as string
				);
				return;
			}
		}
	}

	function scheduleTrigger(
		schedule:
			| { interval: { seconds: number } }
			| { daily: { time: string } }
			| { weekly: { dayOfWeek: number; time: string } }
	) {
		return { schedule: { schedule } };
	}

	function buildTrigger(): unknown {
		switch (triggerKind) {
			case 'manual':
				return 'manual';
			case 'hotkey':
				return {
					hotkey: {
						hotkey: hotkeyDisplay.trim() || 'Ctrl+Alt+A',
						modifiers: Math.max(0, Number(hotkeyModifiers) || 0),
						key: hotkeyKey.trim() || 'KeyA'
					}
				};
			case 'typed':
				return {
					typed: {
						alias: typedAlias.trim()
					}
				};
			case 'schedule-interval':
				return scheduleTrigger({
					interval: { seconds: Math.max(1, Number(scheduleIntervalSeconds) || 1) }
				});
			case 'schedule-daily':
				return scheduleTrigger({ daily: { time: scheduleDailyTime.trim() || '09:00' } });
			case 'schedule-weekly':
				return scheduleTrigger({
					weekly: {
						dayOfWeek: Math.min(6, Math.max(0, Number(scheduleWeeklyDay) || 0)),
						time: scheduleWeeklyTime.trim() || '09:00'
					}
				});
		}
	}

	function parseActions(source: AutomationAction[]) {
		const mapped: EditableAction[] = source.map((action) => {
			const base = defaultAction('hud', action.id || createActionId());
			const actionType = action.actionType;
			if (typeof actionType !== 'object' || !actionType) {
				return {
					...base,
					kind: 'raw',
					rawJson: JSON.stringify(actionType ?? {}, null, 2)
				};
			}

			const payload = actionType as Record<string, unknown>;
			if (typeof payload.typeText === 'object' && payload.typeText) {
				return {
					...base,
					kind: 'typeText',
					text: String((payload.typeText as Record<string, unknown>).text ?? '')
				};
			}
			if (typeof payload.keyCombo === 'object' && payload.keyCombo) {
				const keys = (payload.keyCombo as Record<string, unknown>).keys;
				return {
					...base,
					kind: 'keyCombo',
					keysCsv: Array.isArray(keys) ? keys.map((v) => String(v)).join(', ') : ''
				};
			}
			if (typeof payload.delay === 'object' && payload.delay) {
				return {
					...base,
					kind: 'delay',
					milliseconds: Number((payload.delay as Record<string, unknown>).milliseconds ?? 300)
				};
			}
			if (typeof payload.shell === 'object' && payload.shell) {
				const shell = payload.shell as Record<string, unknown>;
				return {
					...base,
					kind: 'shell',
					command: String(shell.command ?? ''),
					cwd: String(shell.cwd ?? ''),
					timeoutMs: Number(shell.timeoutMs ?? 30000),
					confirmBeforeRun: Boolean(shell.confirmBeforeRun ?? true)
				};
			}
			if (typeof payload.open === 'object' && payload.open) {
				const open = payload.open as Record<string, unknown>;
				return {
					...base,
					kind: 'open',
					target: String(open.target ?? ''),
					targetType: String(open.targetType ?? 'url') as 'url' | 'file' | 'folder' | 'app'
				};
			}
			if (typeof payload.clipboardSet === 'object' && payload.clipboardSet) {
				return {
					...base,
					kind: 'clipboardSet',
					text: String((payload.clipboardSet as Record<string, unknown>).text ?? '')
				};
			}
			if (typeof payload.clipboardAppend === 'object' && payload.clipboardAppend) {
				return {
					...base,
					kind: 'clipboardAppend',
					text: String((payload.clipboardAppend as Record<string, unknown>).text ?? '')
				};
			}
			if (typeof payload.hud === 'object' && payload.hud) {
				return {
					...base,
					kind: 'hud',
					hudTitle: String((payload.hud as Record<string, unknown>).title ?? '')
				};
			}
			if (typeof payload.flareCommand === 'object' && payload.flareCommand) {
				const flare = payload.flareCommand as Record<string, unknown>;
				return {
					...base,
					kind: 'flareCommand',
					flareCommandId: String(flare.commandId ?? ''),
					flareArgsJson: JSON.stringify(flare.args ?? {}, null, 2)
				};
			}
			if (typeof payload.window === 'object' && payload.window) {
				const windowObj = (payload.window as Record<string, unknown>).command;
				return {
					...base,
					kind: 'window',
					windowCommand:
						String(windowObj ?? 'snapActiveWindow') === 'snapActiveWindow'
							? 'snapActiveWindow'
							: 'snapActiveWindow'
				};
			}
			if (typeof payload.process === 'object' && payload.process) {
				const processCommand = (payload.process as Record<string, unknown>).command;
				if (typeof processCommand === 'object' && processCommand) {
					const processObj = processCommand as Record<string, unknown>;
					if (typeof processObj.killProcessByPid === 'object' && processObj.killProcessByPid) {
						return {
							...base,
							kind: 'process',
							processMode: 'pid',
							processPid: Number(
								((processObj.killProcessByPid as Record<string, unknown>).pid ?? 0) as number
							)
						};
					}
					if (typeof processObj.killProcessOnPort === 'object' && processObj.killProcessOnPort) {
						return {
							...base,
							kind: 'process',
							processMode: 'port',
							processPort: Number(
								((processObj.killProcessOnPort as Record<string, unknown>).port ?? 3000) as number
							)
						};
					}
				}
			}

			return {
				...base,
				kind: 'raw',
				rawJson: JSON.stringify(actionType, null, 2)
			};
		});

		actions = mapped.length ? mapped : [defaultAction('hud', createActionId())];
	}

	function buildActionType(action: EditableAction): unknown {
		switch (action.kind) {
			case 'typeText':
				return { typeText: { text: action.text } };
			case 'keyCombo':
				return {
					keyCombo: {
						keys: action.keysCsv
							.split(',')
							.map((v) => v.trim())
							.filter(Boolean)
					}
				};
			case 'delay':
				return { delay: { milliseconds: Math.max(0, Number(action.milliseconds) || 0) } };
			case 'shell': {
				const maxShellTimeout = Math.max(
					1,
					settingsStore.settings.automationMaxShellTimeoutMs || 600000
				);
				return {
					shell: {
						command: action.command,
						cwd: action.cwd.trim() || null,
						timeoutMs: Math.min(
							maxShellTimeout,
							Math.max(
								1,
								Number(action.timeoutMs) ||
									settingsStore.settings.automationDefaultShellTimeoutMs ||
									30000
							)
						),
						confirmBeforeRun: action.confirmBeforeRun
					}
				};
			}
			case 'open':
				return {
					open: {
						target: action.target,
						targetType: action.targetType
					}
				};
			case 'clipboardSet':
				return { clipboardSet: { text: action.text } };
			case 'clipboardAppend':
				return { clipboardAppend: { text: action.text } };
			case 'hud':
				return { hud: { title: action.hudTitle } };
			case 'flareCommand': {
				let args: unknown = {};
				try {
					args = JSON.parse(action.flareArgsJson || '{}');
				} catch {
					args = {};
				}
				return {
					flareCommand: {
						commandId: action.flareCommandId,
						args
					}
				};
			}
			case 'window':
				return {
					window: {
						command: action.windowCommand
					}
				};
			case 'process':
				return {
					process: {
						command:
							action.processMode === 'pid'
								? { killProcessByPid: { pid: Math.max(0, Number(action.processPid) || 0) } }
								: { killProcessOnPort: { port: Math.max(1, Number(action.processPort) || 1) } }
					}
				};
			case 'raw':
				try {
					return JSON.parse(action.rawJson || '{}');
				} catch (error) {
					throw new Error(
						`Invalid raw action JSON for ${action.id || 'action'}: ${error instanceof Error ? error.message : String(error)}`
					);
				}
		}
	}

	function parseInput(input: AutomationInput) {
		name = input.name;
		description = input.description ?? '';
		icon = input.icon ?? '';
		enabled = input.enabled;
		trusted = input.trusted;
		failurePolicy = input.failurePolicy;
		parseTrigger(input.trigger);
		parseActions(input.actions);
		variablesJson = JSON.stringify(input.variables, null, 2);
		observedExecutionFingerprint = executionFingerprint();
		savedExecutionFingerprint = observedExecutionFingerprint;
		validationResult = null;
	}

	function makeDefaultInput(): AutomationInput {
		return {
			name: 'New Automation',
			description: null,
			icon: null,
			enabled: false,
			trusted: false,
			trigger: 'manual',
			actions: [
				{
					id: createActionId(),
					actionType: { hud: { title: 'Automation executed' } }
				}
			],
			variables: [],
			failurePolicy: 'stop'
		};
	}

	function parseDraftInput(): AutomationInput {
		if (!name.trim()) throw new Error('Name is required');
		if (triggerKind === 'typed' && !typedAlias.trim())
			throw new Error('Typed trigger alias is required');
		if (!actions.length) throw new Error('At least one action is required');

		let variables: unknown[];
		try {
			const parsed = JSON.parse(variablesJson || '[]');
			if (!Array.isArray(parsed)) {
				throw new Error('Variables must be a JSON array');
			}
			variables = parsed;
		} catch (error) {
			throw new Error(
				`Invalid variables JSON: ${error instanceof Error ? error.message : String(error)}`
			);
		}

		const builtActions: AutomationAction[] = actions.map((action) => {
			const id = action.id.trim() || createActionId();
			return {
				id,
				actionType: buildActionType(action)
			};
		});

		return {
			name: name.trim(),
			description: description.trim() || null,
			icon: icon.trim() || null,
			enabled,
			trusted,
			trigger: buildTrigger(),
			actions: builtActions,
			variables,
			failurePolicy
		};
	}

	async function refreshList() {
		await automationsStore.fetchAutomations();
		if (!selectedId && automationsStore.automations.length > 0) {
			selectedId = automationsStore.automations[0].id;
		}
	}

	async function loadAutomation(id: string) {
		clearMessages();
		try {
			if (id !== selectedAutomation?.id) resetSamples();
			selectedId = id;
			const automation = await automationsStore.get(id);
			selectedAutomation = automation;
			isCreating = false;
			parseInput(automationToInput(automation));
			savedFingerprint = draftFingerprint();
			showRunChoices = false;
			await loadRuns(id);
		} catch (error) {
			localError = error instanceof Error ? error.message : String(error);
		}
	}

	async function loadRuns(automationId: string) {
		isLoadingRuns = true;
		runError = null;
		selectedRun = null;
		try {
			runs = await automationsStore.getRuns(automationId, 100);
		} catch (error) {
			runError = error instanceof Error ? error.message : String(error);
			runs = [];
		} finally {
			isLoadingRuns = false;
		}
	}

	function newAutomationDraft() {
		clearMessages();
		resetSamples();
		selectedId = null;
		selectedAutomation = null;
		isCreating = true;
		runs = [];
		selectedRun = null;
		parseInput(makeDefaultInput());
		newDraftBaseline = draftFingerprint();
	}

	function escapeVariableBraces(value: string): string {
		return value.replaceAll('{', '{{').replaceAll('}', '}}');
	}

	function openStarterPicker() {
		starterOrigin = document.activeElement instanceof HTMLElement ? document.activeElement : null;
		starterError = null;
		starterFolder = '';
		starterUrl = '';
		starterShortcut = false;
		starterKind = 'project';
		confirmReplaceDraft = false;
		showStarterPicker = true;
	}

	async function closeStarterPicker() {
		showStarterPicker = false;
		starterError = null;
		confirmReplaceDraft = false;
		await tick();
		if (starterOrigin?.isConnected) starterOrigin.focus();
		starterOrigin = null;
	}

	function requestStarterDraft() {
		if (isDraftDirty) {
			confirmReplaceDraft = true;
			return;
		}
		useStarterExample();
	}

	function useStarterExample() {
		starterError = null;
		let input: AutomationInput;
		if (starterKind === 'project') {
			const folder = starterFolder.trim();
			const url = starterUrl.trim();
			if (!folder.startsWith('/')) {
				starterError = 'Enter an absolute project folder path.';
				return;
			}
			let parsedUrl: URL;
			try {
				parsedUrl = new URL(url);
			} catch {
				starterError = 'Enter an HTTP or HTTPS address without a username or password.';
				return;
			}
			if (!/^https?:\/\//i.test(url) || parsedUrl.username || parsedUrl.password) {
				starterError = 'Enter an HTTP or HTTPS address without a username or password.';
				return;
			}
			input = {
				name: 'Open a project',
				description: 'Open a project folder and its web URL.',
				icon: null,
				enabled: false,
				trusted: false,
				trigger: starterShortcut
					? { hotkey: { hotkey: 'Ctrl+Alt+D', modifiers: 3, key: 'KeyD' } }
					: 'manual',
				actions: [
					{
						id: createActionId(),
						actionType: { open: { target: escapeVariableBraces(folder), targetType: 'folder' } }
					},
					{
						id: createActionId(),
						actionType: { open: { target: escapeVariableBraces(url), targetType: 'url' } }
					}
				],
				variables: [],
				failurePolicy: 'stop'
			};
		} else {
			input = {
				name: 'Copy latest download path',
				description: 'Copy the path of the latest download and confirm it.',
				icon: null,
				enabled: false,
				trusted: false,
				trigger: starterShortcut
					? { hotkey: { hotkey: 'Ctrl+Alt+D', modifiers: 3, key: 'KeyD' } }
					: 'manual',
				actions: [
					{
						id: createActionId(),
						actionType: { clipboardSet: { text: '{download.latest.path}' } }
					},
					{
						id: createActionId(),
						actionType: { hud: { title: 'Latest download path copied' } }
					}
				],
				variables: [],
				failurePolicy: 'stop'
			};
		}

		clearMessages();
		resetSamples();
		selectedId = null;
		selectedAutomation = null;
		isCreating = true;
		runs = [];
		selectedRun = null;
		parseInput(input);
		// The picker has already collected user input. Only a blank New draft is pristine.
		newDraftBaseline = null;
		showRunChoices = false;
		showStarterPicker = false;
		confirmReplaceDraft = false;
		statusMessage =
			'Example added as a disabled, untrusted draft. Review it, then preview or validate.';
		void tick().then(() => {
			nameInputEl?.focus();
		});
	}

	async function saveDraft(): Promise<Automation | null> {
		clearMessages();
		validationResult = null;
		isSaving = true;
		try {
			const input = parseDraftInput();
			if (isCreating || !selectedAutomation) {
				const created = await automationsStore.create(input);
				statusMessage = `Created automation "${created.name}"`;
				await refreshList();
				await loadAutomation(created.id);
				onChanged?.();
				return created;
			}
			const updated = await automationsStore.update(selectedAutomation.id, input);
			statusMessage = `Saved automation "${updated.name}"`;
			await refreshList();
			await loadAutomation(updated.id);
			onChanged?.();
			return updated;
		} catch (error) {
			localError = error instanceof Error ? error.message : String(error);
			return null;
		} finally {
			isSaving = false;
		}
	}

	async function validateDraft() {
		clearMessages();
		try {
			const input = parseDraftInput();
			validationResult = await automationsStore.validate(input);
			if (validationResult.valid) {
				statusMessage = 'Validation passed';
			}
		} catch (error) {
			localError = error instanceof Error ? error.message : String(error);
			validationResult = null;
		}
	}

	async function previewDraft() {
		const requestId = ++previewRequestId;
		const fingerprint = previewFingerprint;
		previewResult = null;
		previewError = null;
		previewBusy = true;
		try {
			const input = parseDraftInput();
			const samples = {
				...(sampleInput ? { input: sampleInput } : {}),
				...(sampleClipboard ? { clipboard: sampleClipboard } : {}),
				...(sampleSelection ? { selection: sampleSelection } : {}),
				...(sampleLatestDownloadPath ? { latestDownloadPath: sampleLatestDownloadPath } : {})
			};
			const result = await automationsStore.preview(input, samples);
			if (requestId === previewRequestId && fingerprint === previewFingerprint) {
				previewResult = result;
			}
		} catch (error) {
			if (requestId === previewRequestId && fingerprint === previewFingerprint) {
				previewError =
					error instanceof Error &&
					/^(Name is required|Typed trigger alias is required|At least one action is required)$/.test(
						error.message
					)
						? error.message
						: 'Could not preview this workflow. Check the draft fields and JSON.';
			}
		} finally {
			if (requestId === previewRequestId) previewBusy = false;
		}
	}

	function handlePreviewShortcut(event: KeyboardEvent) {
		if (event.key === 'Escape' && showStarterPicker) {
			event.preventDefault();
			void closeStarterPicker();
			return;
		}
		if (showStarterPicker) {
			if (event.key === 'Tab' && starterDialogEl) {
				const focusable = Array.from(
					starterDialogEl.querySelectorAll<HTMLElement>(
						'button:not([disabled]), input:not([disabled]), select:not([disabled]), [tabindex]:not([tabindex="-1"])'
					)
				);
				if (focusable.length) {
					const first = focusable[0];
					const last = focusable[focusable.length - 1];
					if (
						event.shiftKey &&
						(document.activeElement === first || !starterDialogEl.contains(document.activeElement))
					) {
						event.preventDefault();
						last.focus();
					} else if (
						!event.shiftKey &&
						(document.activeElement === last || !starterDialogEl.contains(document.activeElement))
					) {
						event.preventDefault();
						first.focus();
					}
				}
			}
			return;
		}
		if (
			event.key === 'Escape' &&
			document.activeElement === previewPanel &&
			previewOrigin?.isConnected
		) {
			event.preventDefault();
			previewOrigin.focus();
			previewOrigin = null;
			return;
		}
		if ((event.ctrlKey || event.metaKey) && event.shiftKey && event.key.toLowerCase() === 'p') {
			event.preventDefault();
			if (event.repeat || previewBusy) return;
			const origin = document.activeElement;
			if (origin instanceof HTMLElement && origin !== previewPanel) previewOrigin = origin;
			previewPanel.focus();
			void previewDraft();
		}
	}

	async function duplicateSelected() {
		if (!selectedAutomation) return;
		clearMessages();
		try {
			const copy = await automationsStore.duplicate(selectedAutomation.id);
			statusMessage = `Duplicated as "${copy.name}"`;
			await refreshList();
			await loadAutomation(copy.id);
			onChanged?.();
		} catch (error) {
			localError = error instanceof Error ? error.message : String(error);
		}
	}

	async function deleteSelected() {
		if (!selectedAutomation) return;
		if (!confirm(`Delete automation "${selectedAutomation.name}"?`)) return;
		clearMessages();
		try {
			await automationsStore.delete(selectedAutomation.id);
			statusMessage = `Deleted "${selectedAutomation.name}"`;
			await refreshList();
			onChanged?.();
			const next = automationsStore.automations[0];
			if (next) {
				await loadAutomation(next.id);
			} else {
				newAutomationDraft();
			}
		} catch (error) {
			localError = error instanceof Error ? error.message : String(error);
		}
	}

	async function runSelected() {
		if (!selectedAutomation) return;
		if (isDraftDirty) {
			showRunChoices = true;
			return;
		}
		await runSaved();
	}

	async function runSaved() {
		if (!selectedAutomation || isRunning) return;
		clearMessages();
		isRunning = true;
		try {
			await automationsStore.runNow(selectedAutomation.id, null, selectedAutomation.updatedAt);
			statusMessage = `Started run for "${selectedAutomation.name}"`;
			await loadRuns(selectedAutomation.id);
			onChanged?.();
		} catch (error) {
			localError = error instanceof Error ? error.message : String(error);
		} finally {
			isRunning = false;
		}
	}

	async function saveAndRun() {
		showRunChoices = false;
		const saved = await saveDraft();
		if (!saved) return;
		if (saved.id !== selectedAutomation?.id || saved.updatedAt !== selectedAutomation.updatedAt) {
			localError = 'The saved workflow changed. Reload it before running.';
			return;
		}
		await runSaved();
	}

	async function exportSelected() {
		if (!selectedAutomation) return;
		clearMessages();
		try {
			const payload = await automationsStore.export([selectedAutomation.id]);
			importExportJson = payload;
			showImportExport = true;
			await writeText(payload).catch(() => {});
			statusMessage = `Exported "${selectedAutomation.name}" (copied to clipboard)`;
		} catch (error) {
			localError = error instanceof Error ? error.message : String(error);
		}
	}

	async function importFromJson() {
		clearMessages();
		try {
			if (!importExportJson.trim()) {
				throw new Error('Paste export JSON first');
			}
			const imported = await automationsStore.import(importExportJson, false);
			statusMessage = `Imported ${imported.length} automation${imported.length === 1 ? '' : 's'}`;
			await refreshList();
			onChanged?.();
			if (imported.length > 0) {
				await loadAutomation(imported[0].id);
			}
		} catch (error) {
			localError = error instanceof Error ? error.message : String(error);
		}
	}

	async function toggleEnabled(automation: AutomationSummary, nextEnabled: boolean) {
		clearMessages();
		try {
			await automationsStore.setEnabled(automation.id, nextEnabled);
			statusMessage = `${nextEnabled ? 'Enabled' : 'Disabled'} "${automation.name}"`;
			await refreshList();
			if (selectedId === automation.id) {
				await loadAutomation(automation.id);
			}
			onChanged?.();
		} catch (error) {
			localError = error instanceof Error ? error.message : String(error);
		}
	}

	async function openRun(runId: string) {
		clearMessages();
		try {
			selectedRun = await automationsStore.getRun(runId);
		} catch (error) {
			runError = error instanceof Error ? error.message : String(error);
		}
	}

	async function cancelRun(runId: string) {
		clearMessages();
		try {
			await automationsStore.cancelRun(runId);
			statusMessage = 'Run cancelled';
			if (selectedAutomation) await loadRuns(selectedAutomation.id);
			if (selectedRun?.id === runId) selectedRun = await automationsStore.getRun(runId);
		} catch (error) {
			runError = error instanceof Error ? error.message : String(error);
		}
	}

	function addAction(kind: ActionKind) {
		actions = [...actions, defaultAction(kind, createActionId())];
	}

	function removeAction(index: number) {
		if (actions.length <= 1) return;
		actions = actions.filter((_, i) => i !== index);
	}

	function moveAction(index: number, direction: -1 | 1) {
		const nextIndex = index + direction;
		if (nextIndex < 0 || nextIndex >= actions.length) return;
		const next = [...actions];
		const item = next[index];
		next[index] = next[nextIndex];
		next[nextIndex] = item;
		actions = next;
	}

	function appendVariableToken(
		index: number,
		field: 'text' | 'command' | 'target' | 'hudTitle',
		token: string
	) {
		const next = [...actions];
		const current = next[index];
		next[index] = {
			...current,
			[field]: `${current[field] ?? ''}${token}`
		};
		actions = next;
	}

	onMount(() => {
		const handleFocusIn = (event: FocusEvent) => rememberFocusedElement(event.target);
		const handleWindowFocus = () => {
			void restoreFocus();
		};
		const handleVisibilityChange = () => {
			if (!document.hidden) {
				void restoreFocus();
			}
		};

		void restoreFocus();
		document.addEventListener('focusin', handleFocusIn);
		window.addEventListener('keydown', handlePreviewShortcut);
		window.addEventListener('focus', handleWindowFocus);
		document.addEventListener('visibilitychange', handleVisibilityChange);

		const unlistenPromise = listen<AutomationRunStatusEvent>('automation-run-updated', (event) => {
			const payload = event.payload;
			if (!payload || !selectedAutomation) return;
			if (payload.automationId !== selectedAutomation.id) return;
			void loadRuns(selectedAutomation.id);
			if (selectedRun?.id === payload.runId) {
				void openRun(payload.runId);
			}
			void refreshList();
		});

		void (async () => {
			await refreshList();
			const targetId =
				initialAutomationId &&
				automationsStore.automations.some((item) => item.id === initialAutomationId)
					? initialAutomationId
					: automationsStore.automations[0]?.id;
			if (targetId) {
				await loadAutomation(targetId);
				if (initialRunId) {
					await openRun(initialRunId);
				}
			} else {
				newAutomationDraft();
			}
		})();

		return () => {
			document.removeEventListener('focusin', handleFocusIn);
			window.removeEventListener('keydown', handlePreviewShortcut);
			window.removeEventListener('focus', handleWindowFocus);
			document.removeEventListener('visibilitychange', handleVisibilityChange);
			void unlistenPromise.then((unlisten) => unlisten());
		};
	});
</script>

<main class="bg-background text-foreground flex h-screen flex-col" bind:this={rootEl}>
	<header class="border-border flex items-center gap-3 border-b px-4 py-3">
		<button
			class="border-border bg-card hover:bg-accent rounded-md border px-3 py-1.5 text-sm"
			onclick={onBack}
		>
			Back
		</button>
		<h1 class="text-lg font-semibold">Automations</h1>
		<div class="flex-1"></div>
		<button
			class="border-border bg-card hover:bg-accent rounded-md border px-3 py-1.5 text-sm"
			onclick={() => refreshList()}
			disabled={automationsStore.isLoading}
		>
			Refresh
		</button>
		<button
			class="rounded-md border border-emerald-500 bg-emerald-600 px-3 py-1.5 text-sm text-white hover:bg-emerald-500"
			onclick={newAutomationDraft}
		>
			New
		</button>
		<button
			class="border-border bg-card hover:bg-accent rounded-md border px-3 py-1.5 text-sm"
			onclick={openStarterPicker}
		>
			Start from example
		</button>
	</header>
	{#if showStarterPicker}
		<div class="fixed inset-0 z-50 flex items-center justify-center bg-black/60 p-4">
			<dialog
				bind:this={starterDialogEl}
				aria-modal="true"
				aria-labelledby="starter-title"
				class="bg-card text-foreground m-auto max-h-[90vh] w-full max-w-lg overflow-y-auto rounded-lg border border-zinc-700 p-4 shadow-xl"
			>
				<h2 id="starter-title" class="mb-1 text-base font-semibold">Start from example</h2>
				<p class="text-muted-foreground mb-3 text-xs">
					Examples become new disabled, untrusted drafts. Cancelling leaves the current editor
					untouched.
				</p>
				<label class="mb-3 flex flex-col gap-1 text-sm">
					<span>Example</span>
					<select
						class="border-border bg-background rounded border px-2 py-1.5"
						bind:this={starterSelectEl}
						bind:value={starterKind}
					>
						<option value="project">Open a project</option>
						<option value="download">Copy latest download path</option>
					</select>
				</label>
				{#if starterKind === 'project'}
					<label class="mb-3 flex flex-col gap-1 text-sm">
						<span>Absolute project folder</span>
						<input
							class="border-border bg-background rounded border px-2 py-1.5"
							placeholder="/home/me/project"
							bind:value={starterFolder}
						/>
					</label>
					<label class="mb-3 flex flex-col gap-1 text-sm">
						<span>Project URL</span>
						<input
							type="url"
							class="border-border bg-background rounded border px-2 py-1.5"
							placeholder="https://example.com"
							bind:value={starterUrl}
						/>
					</label>
				{:else}
					<p class="mb-3 rounded border border-zinc-700 p-2 text-xs">
						The workflow resolves <code>{'{download.latest.path}'}</code> at run time. If there is no
						current download, it stops before changing the clipboard.
					</p>
				{/if}
				<label class="mb-3 flex items-center gap-2 text-sm">
					<input type="checkbox" bind:checked={starterShortcut} />
					Add Ctrl+Alt+D shortcut
				</label>
				{#if starterError}<p role="alert" class="mb-3 text-sm text-red-300">{starterError}</p>{/if}
				{#if confirmReplaceDraft}
					<div class="mb-3 rounded border border-amber-500/50 bg-amber-500/10 p-2 text-sm">
						<p class="mb-2">
							This replaces your current unsaved draft. Save it first or keep editing.
						</p>
						<div class="flex gap-2">
							<button class="rounded border px-2 py-1" onclick={closeStarterPicker}
								>Keep editing</button
							>
							<button class="rounded border border-amber-500 px-2 py-1" onclick={useStarterExample}>
								Replace draft
							</button>
						</div>
					</div>
				{:else}
					<div class="flex justify-end gap-2">
						<button
							class="border-border bg-card hover:bg-accent rounded border px-3 py-1.5 text-sm"
							onclick={closeStarterPicker}
						>
							Cancel
						</button>
						<button
							class="rounded border border-emerald-500 bg-emerald-600 px-3 py-1.5 text-sm text-white"
							onclick={requestStarterDraft}
						>
							Create draft
						</button>
					</div>
				{/if}
			</dialog>
		</div>
	{/if}

	<div class="grid min-h-0 flex-1 grid-cols-[320px_1fr]">
		<aside class="border-border border-r">
			<div class="border-border border-b p-3">
				<input
					type="text"
					class="border-border bg-background w-full rounded-md border px-3 py-2 text-sm"
					placeholder="Search automations..."
					bind:value={searchText}
					bind:this={searchInputEl}
				/>
				<div class="mt-2 flex items-center gap-3 text-xs">
					<label class="flex items-center gap-2">
						<input type="checkbox" bind:checked={filterEnabledOnly} />
						Enabled only
					</label>
					<label class="flex items-center gap-2">
						<input type="checkbox" bind:checked={filterFailedOnly} />
						Failed only
					</label>
				</div>
			</div>
			<div class="h-[calc(100vh-112px)] overflow-y-auto">
				{#if automationsStore.isLoading}
					<div class="text-muted-foreground p-4 text-sm">Loading automations...</div>
				{:else if filteredAutomations.length === 0}
					<div class="text-muted-foreground p-4 text-sm">No automations found.</div>
				{:else}
					{#each filteredAutomations as automation (automation.id)}
						<button
							class="hover:bg-accent/60 border-border flex w-full flex-col items-start gap-1 border-b px-4 py-3 text-left"
							class:bg-accent={selectedId === automation.id}
							onclick={() => loadAutomation(automation.id)}
						>
							<div class="flex w-full items-center gap-2">
								<span class="font-medium">{automation.name}</span>
								<span class="ml-auto text-xs">{automation.enabled ? 'Enabled' : 'Disabled'}</span>
							</div>
							<div class="text-muted-foreground text-xs">{automation.triggerSummary}</div>
							{#if automation.triggerError}
								<span class="text-xs text-amber-300">Trigger unavailable</span>
							{/if}
							<div class="text-muted-foreground text-xs">
								Last run: {statusChip(automation.lastRunStatus)} ({formatDate(
									automation.lastRunAt
								)})
							</div>
							<label class="mt-1 flex items-center gap-2 text-xs">
								<input
									type="checkbox"
									checked={automation.enabled}
									onchange={(event) =>
										toggleEnabled(automation, (event.currentTarget as HTMLInputElement).checked)}
								/>
								Enable trigger
							</label>
						</button>
					{/each}
				{/if}
			</div>
		</aside>

		<section class="min-h-0 overflow-y-auto p-4">
			{#if selectedSummary?.triggerError}
				{@const item = selectedSummary}
				<div
					role="alert"
					class="mb-3 rounded-md border border-amber-500/50 bg-amber-500/10 p-3 text-sm text-amber-200"
				>
					<p>Flare couldn't register this trigger. The workflow is still enabled.</p>
					<p class="my-1 text-xs break-words">{bounded(item.triggerError)}</p>
					<button
						class="rounded border border-amber-500/50 px-2 py-1 text-xs"
						disabled={retrying}
						onclick={() => retryTrigger(item)}
					>
						{retrying ? 'Retrying…' : 'Retry trigger'}
					</button>
				</div>
			{/if}
			{#if localError}
				<div
					class="mb-3 rounded-md border border-red-500/50 bg-red-500/10 px-3 py-2 text-sm text-red-200"
				>
					{bounded(localError)}
				</div>
			{/if}
			{#if statusMessage}
				<div
					class="mb-3 rounded-md border border-emerald-500/50 bg-emerald-500/10 px-3 py-2 text-sm text-emerald-200"
				>
					{statusMessage}
				</div>
			{/if}

			<div class="mb-4 flex flex-wrap items-center gap-2">
				<button
					class="rounded-md border border-emerald-500 bg-emerald-600 px-3 py-1.5 text-sm text-white hover:bg-emerald-500 disabled:opacity-50"
					onclick={saveDraft}
					disabled={isSaving}
				>
					{isSaving ? 'Saving...' : 'Save'}
				</button>
				<button
					class="border-border bg-card hover:bg-accent rounded-md border px-3 py-1.5 text-sm"
					onclick={validateDraft}
				>
					Validate
				</button>
				<button
					class="border-border bg-card hover:bg-accent rounded-md border px-3 py-1.5 text-sm"
					onclick={previewDraft}
					disabled={previewBusy}
					aria-keyshortcuts="Control+Shift+P Meta+Shift+P"
				>
					{previewBusy ? 'Previewing…' : 'Preview (Ctrl/⌘+Shift+P)'}
				</button>
				<button
					class="border-border bg-card hover:bg-accent rounded-md border px-3 py-1.5 text-sm"
					onclick={runSelected}
					disabled={!selectedAutomation || isRunning || isSaving}
				>
					{isRunning ? 'Running...' : isDraftDirty ? 'Run saved' : 'Run Now'}
				</button>
				<button
					class="border-border bg-card hover:bg-accent rounded-md border px-3 py-1.5 text-sm"
					onclick={duplicateSelected}
					disabled={!selectedAutomation}
				>
					Duplicate
				</button>
				<button
					class="border-border bg-card hover:bg-accent rounded-md border px-3 py-1.5 text-sm"
					onclick={exportSelected}
					disabled={!selectedAutomation}
				>
					Export
				</button>
				<button
					class="border-border bg-card hover:bg-accent rounded-md border px-3 py-1.5 text-sm"
					onclick={() => (showImportExport = !showImportExport)}
				>
					{showImportExport ? 'Hide Import' : 'Import'}
				</button>
				<button
					class="rounded-md border border-red-600 bg-red-700 px-3 py-1.5 text-sm text-white hover:bg-red-600 disabled:opacity-50"
					onclick={deleteSelected}
					disabled={!selectedAutomation}
				>
					Delete
				</button>
			</div>
			<section
				class="focus-visible:ring-ring mb-4 rounded-md border border-zinc-700 p-3 focus-visible:ring-2"
				aria-label="Workflow preview"
				bind:this={previewPanel}
				tabindex="-1"
				aria-busy={previewBusy}
			>
				<h2 class="mb-1 text-sm font-semibold">Workflow preview</h2>
				<p class="text-muted-foreground mb-3 text-xs">
					Preview never runs steps, saves, or reads the real clipboard. Runtime values stay symbolic
					unless you enter sample values.
				</p>
				<details class="mb-3">
					<summary class="cursor-pointer text-xs">Optional sample values</summary>
					<div class="mt-2 grid grid-cols-2 gap-2">
						<label class="flex flex-col gap-1 text-xs"
							>Input
							<input
								class="border-border bg-background rounded border px-2 py-1"
								bind:value={sampleInput}
							/>
						</label>
						<label class="flex flex-col gap-1 text-xs"
							>Clipboard
							<input
								class="border-border bg-background rounded border px-2 py-1"
								bind:value={sampleClipboard}
							/>
						</label>
						<label class="flex flex-col gap-1 text-xs"
							>Selection
							<input
								class="border-border bg-background rounded border px-2 py-1"
								bind:value={sampleSelection}
							/>
						</label>
						<label class="flex flex-col gap-1 text-xs"
							>Latest download path
							<input
								class="border-border bg-background rounded border px-2 py-1"
								bind:value={sampleLatestDownloadPath}
							/>
						</label>
					</div>
				</details>
				{#if previewError}
					<div role="alert" class="rounded border border-red-500/50 bg-red-500/10 p-2 text-xs">
						Preview failed: {bounded(previewError)}
					</div>
				{:else if previewResult}
					<div role="status" class="mb-2 text-xs font-medium">
						Validation: {previewResult.validation.valid ? 'Valid' : 'Invalid'} · Risk: {previewResult
							.validation.riskLevel}
					</div>
					{#each [...previewResult.validation.errors.map( (issue) => ({ ...issue, kind: 'Error' }) ), ...previewResult.validation.warnings.map( (issue) => ({ ...issue, kind: 'Warning' }) )] as issue, index (index)}
						<div
							class="mb-1 text-xs"
							class:text-red-300={issue.kind === 'Error'}
							class:text-amber-200={issue.kind === 'Warning'}
						>
							{issue.kind} · {issue.path}: {issue.message}
						</div>
					{/each}
					<ol class="mt-2 space-y-2">
						{#each previewResult.steps as step, index (index)}
							{@const blocked = previewResult.validation.errors.some(
								(issue) => issue.path.includes(`actions[${index}]`) || issue.path === step.id
							)}
							<li
								class="rounded border p-2 text-xs"
								class:border-red-500={blocked}
								class:border-zinc-700={!blocked}
							>
								<div class="font-medium">Step {index + 1} · {step.effect}</div>
								{#if blocked}<div class="mt-1 text-red-300">
										Blocked by a validation error in this step.
									</div>{/if}
								<div class="text-muted-foreground">
									Risk: {step.riskLevel}{step.requiresConfirmation
										? ' · Confirmation required'
										: ''}
								</div>
								{#each step.fields as field (field.path)}
									{@const fieldInvalid = previewResult.validation.errors.some(
										(issue) => issue.path === field.path || issue.path.startsWith(`${field.path}.`)
									)}
									<div class="mt-1" class:text-red-300={fieldInvalid}>
										<span class="font-medium">{field.label}:</span>
										<code class="break-all">{field.value}</code>
										{#if field.unresolved.length}<span class="text-amber-200">
												· Runtime value: {field.unresolved.join(', ')}</span
											>{/if}
									</div>
								{/each}
							</li>
						{/each}
					</ol>
				{/if}
			</section>
			{#if showRunChoices && isDraftDirty}
				<div class="mb-4 rounded-md border border-amber-500/50 bg-amber-500/10 p-3 text-sm">
					<p class="mb-2">The draft has unsaved changes. Choose which version to run.</p>
					<div class="flex gap-2">
						<button class="rounded border px-2 py-1" onclick={saveAndRun} disabled={isSaving}
							>Save and run</button
						>
						<button
							class="rounded border px-2 py-1"
							onclick={() => {
								showRunChoices = false;
								void runSaved();
							}}>Run saved version</button
						>
						<button class="rounded border px-2 py-1" onclick={() => (showRunChoices = false)}
							>Cancel</button
						>
					</div>
				</div>
			{/if}

			{#if showImportExport}
				<div class="mb-4 rounded-md border border-zinc-700 p-3">
					<div class="mb-2 text-sm font-semibold">Import / Export JSON</div>
					<textarea
						class="border-border bg-background min-h-[140px] w-full rounded border px-3 py-2 font-mono text-xs"
						bind:value={importExportJson}
						placeholder="Paste export payload here, then click &quot;Import JSON&quot;"
					></textarea>
					<div class="mt-2 flex items-center gap-3">
						<div class="text-muted-foreground text-xs">
							Imported workflows always start disabled and untrusted. If any item fails, Flare
							imports nothing.
						</div>
						<button
							class="rounded border border-emerald-500 bg-emerald-600 px-3 py-1.5 text-xs text-white hover:bg-emerald-500"
							onclick={importFromJson}
						>
							Import JSON
						</button>
					</div>
				</div>
			{/if}

			<div class="grid grid-cols-2 gap-3">
				<label class="flex flex-col gap-1">
					<span class="text-sm font-medium">Name</span>
					<input
						type="text"
						class="border-border bg-background rounded-md border px-3 py-2 text-sm"
						bind:this={nameInputEl}
						bind:value={name}
					/>
				</label>
				<label class="flex flex-col gap-1">
					<span class="text-sm font-medium">Icon (optional)</span>
					<input
						type="text"
						class="border-border bg-background rounded-md border px-3 py-2 text-sm"
						bind:value={icon}
					/>
				</label>
				<label class="col-span-2 flex flex-col gap-1">
					<span class="text-sm font-medium">Description</span>
					<input
						type="text"
						class="border-border bg-background rounded-md border px-3 py-2 text-sm"
						bind:value={description}
					/>
				</label>
			</div>

			<div class="mt-3 flex flex-wrap gap-4 text-sm">
				<label class="flex items-center gap-2"
					><input type="checkbox" bind:checked={enabled} /> Enabled</label
				>
				<label class="flex items-center gap-2"
					><input type="checkbox" bind:checked={trusted} disabled={trustNeedsSave} /> Trusted</label
				>
				{#if trustNeedsSave}
					<span class="text-muted-foreground text-xs"
						>Save these changes before marking this workflow as trusted.</span
					>
				{/if}
				<label class="flex items-center gap-2">
					<span>Failure policy</span>
					<select
						class="border-border bg-background rounded-md border px-2 py-1"
						bind:value={failurePolicy}
					>
						<option value="stop">stop</option>
						<option value="continue">continue</option>
						<option value="ask">ask</option>
					</select>
				</label>
			</div>

			<div class="mt-5 rounded-md border border-zinc-700 p-3">
				<h2 class="mb-3 text-sm font-semibold">Trigger</h2>
				<div class="mb-3">
					<select
						class="border-border bg-background rounded-md border px-2 py-1 text-sm"
						bind:value={triggerKind}
					>
						<option value="manual">Manual</option>
						<option value="hotkey">Hotkey</option>
						<option value="typed">Typed Alias</option>
						<option value="schedule-interval">Schedule: Interval</option>
						<option value="schedule-daily">Schedule: Daily</option>
						<option value="schedule-weekly">Schedule: Weekly</option>
					</select>
				</div>
				{#if triggerKind === 'hotkey'}
					<div class="grid grid-cols-3 gap-2">
						<label class="flex flex-col gap-1">
							<span class="text-xs">Display</span>
							<input
								class="border-border bg-background rounded border px-2 py-1 text-xs"
								bind:value={hotkeyDisplay}
							/>
						</label>
						<label class="flex flex-col gap-1">
							<span class="text-xs">Modifiers</span>
							<input
								type="number"
								min="0"
								class="border-border bg-background rounded border px-2 py-1 text-xs"
								bind:value={hotkeyModifiers}
							/>
						</label>
						<label class="flex flex-col gap-1">
							<span class="text-xs">Key</span>
							<input
								class="border-border bg-background rounded border px-2 py-1 text-xs"
								bind:value={hotkeyKey}
							/>
						</label>
					</div>
				{:else if triggerKind === 'typed'}
					<label class="flex flex-col gap-1">
						<span class="text-xs">Alias</span>
						<input
							class="border-border bg-background rounded border px-2 py-1 text-xs"
							bind:value={typedAlias}
						/>
					</label>
				{:else if triggerKind === 'schedule-interval'}
					<label class="flex flex-col gap-1">
						<span class="text-xs">Every N seconds</span>
						<input
							type="number"
							min="1"
							class="border-border bg-background rounded border px-2 py-1 text-xs"
							bind:value={scheduleIntervalSeconds}
						/>
					</label>
				{:else if triggerKind === 'schedule-daily'}
					<label class="flex flex-col gap-1">
						<span class="text-xs">Time (HH:MM)</span>
						<input
							class="border-border bg-background rounded border px-2 py-1 text-xs"
							bind:value={scheduleDailyTime}
						/>
					</label>
				{:else if triggerKind === 'schedule-weekly'}
					<div class="grid grid-cols-2 gap-2">
						<label class="flex flex-col gap-1">
							<span class="text-xs">Day (0=Mon..6=Sun)</span>
							<input
								type="number"
								min="0"
								max="6"
								class="border-border bg-background rounded border px-2 py-1 text-xs"
								bind:value={scheduleWeeklyDay}
							/>
						</label>
						<label class="flex flex-col gap-1">
							<span class="text-xs">Time (HH:MM)</span>
							<input
								class="border-border bg-background rounded border px-2 py-1 text-xs"
								bind:value={scheduleWeeklyTime}
							/>
						</label>
					</div>
				{/if}
			</div>

			<div class="mt-5 rounded-md border border-zinc-700 p-3">
				<div class="mb-3 flex items-center">
					<h2 class="text-sm font-semibold">Actions</h2>
					<div class="ml-auto flex items-center gap-2">
						<select
							class="border-border bg-background rounded-md border px-2 py-1 text-xs"
							id="new-action-kind"
						>
							<option value="hud">HUD</option>
							<option value="typeText">Type Text</option>
							<option value="keyCombo">Key Combo</option>
							<option value="delay">Delay</option>
							<option value="shell">Shell</option>
							<option value="open">Open</option>
							<option value="clipboardSet">Clipboard Set</option>
							<option value="clipboardAppend">Clipboard Append</option>
							<option value="flareCommand">Flare Command</option>
							<option value="window">Window</option>
							<option value="process">Process</option>
							<option value="raw">Raw JSON</option>
						</select>
						<button
							class="border-border bg-card hover:bg-accent rounded-md border px-2 py-1 text-xs"
							onclick={() => {
								const select = document.getElementById(
									'new-action-kind'
								) as HTMLSelectElement | null;
								addAction((select?.value as ActionKind) ?? 'hud');
							}}
						>
							Add
						</button>
					</div>
				</div>

				<div class="space-y-3">
					{#each actions as action, index (action.id)}
						<div class="rounded-md border border-zinc-800 p-2">
							<div class="mb-2 flex items-center gap-2">
								<div class="text-xs font-semibold">#{index + 1}</div>
								<input
									class="border-border bg-background rounded border px-2 py-1 text-xs"
									bind:value={action.id}
									placeholder={`step-${index + 1}`}
								/>
								<select
									class="border-border bg-background rounded border px-2 py-1 text-xs"
									bind:value={action.kind}
								>
									<option value="typeText">typeText</option>
									<option value="keyCombo">keyCombo</option>
									<option value="delay">delay</option>
									<option value="shell">shell</option>
									<option value="open">open</option>
									<option value="clipboardSet">clipboardSet</option>
									<option value="clipboardAppend">clipboardAppend</option>
									<option value="hud">hud</option>
									<option value="flareCommand">flareCommand</option>
									<option value="window">window</option>
									<option value="process">process</option>
									<option value="raw">raw</option>
								</select>
								<div class="ml-auto flex gap-1">
									<button
										class="border-border bg-card rounded border px-2 py-1 text-xs"
										onclick={() => moveAction(index, -1)}>Up</button
									>
									<button
										class="border-border bg-card rounded border px-2 py-1 text-xs"
										onclick={() => moveAction(index, 1)}>Down</button
									>
									<button
										class="rounded border border-red-600 bg-red-700 px-2 py-1 text-xs text-white"
										onclick={() => removeAction(index)}
									>
										Remove
									</button>
								</div>
							</div>

							{#if action.kind === 'typeText' || action.kind === 'clipboardSet' || action.kind === 'clipboardAppend'}
								<input
									class="border-border bg-background w-full rounded border px-2 py-1 text-xs"
									bind:value={action.text}
									placeholder="Text"
								/>
								<div class="mt-1 flex flex-wrap gap-1">
									{#each quickVariableTokens as token (token)}
										<button
											class="border-border bg-card hover:bg-accent rounded border px-1.5 py-0.5 text-[10px]"
											onclick={() => appendVariableToken(index, 'text', token)}
										>
											{token}
										</button>
									{/each}
								</div>
							{:else if action.kind === 'keyCombo'}
								<input
									class="border-border bg-background w-full rounded border px-2 py-1 text-xs"
									bind:value={action.keysCsv}
									placeholder="Ctrl, Shift, V"
								/>
							{:else if action.kind === 'delay'}
								<input
									type="number"
									min="0"
									class="border-border bg-background w-full rounded border px-2 py-1 text-xs"
									bind:value={action.milliseconds}
								/>
							{:else if action.kind === 'shell'}
								<div class="grid grid-cols-2 gap-2">
									<input
										class="border-border bg-background col-span-2 rounded border px-2 py-1 text-xs"
										bind:value={action.command}
										placeholder="Command"
									/>
									<div class="col-span-2 mt-[-4px] flex flex-wrap gap-1">
										{#each quickVariableTokens as token (token)}
											<button
												class="border-border bg-card hover:bg-accent rounded border px-1.5 py-0.5 text-[10px]"
												onclick={() => appendVariableToken(index, 'command', token)}
											>
												{token}
											</button>
										{/each}
									</div>
									<input
										class="border-border bg-background rounded border px-2 py-1 text-xs"
										bind:value={action.cwd}
										placeholder="CWD (optional)"
									/>
									<input
										type="number"
										min="1"
										max="600000"
										class="border-border bg-background rounded border px-2 py-1 text-xs"
										bind:value={action.timeoutMs}
										placeholder="Timeout ms (1..600000)"
									/>
									<p class="text-muted-foreground col-span-2 text-xs">
										Shell commands always require confirmation. Scheduled runs containing one are
										blocked.
									</p>
								</div>
							{:else if action.kind === 'open'}
								<div class="grid grid-cols-2 gap-2">
									<input
										class="border-border bg-background col-span-2 rounded border px-2 py-1 text-xs"
										bind:value={action.target}
										placeholder={action.targetType === 'app'
											? 'Choose an app or enter an executable'
											: 'Target'}
										list={action.targetType === 'app' ? `app-targets-${index}` : undefined}
									/>
									{#if action.targetType === 'app'}
										<datalist id={`app-targets-${index}`}>
											{#each appsStore.apps as app (app.id)}
												<option value={app.id}>{appLabel(app)}</option>
											{/each}
										</datalist>
									{/if}
									<div class="col-span-2 mt-[-4px] flex flex-wrap gap-1">
										{#each quickVariableTokens as token (token)}
											<button
												class="border-border bg-card hover:bg-accent rounded border px-1.5 py-0.5 text-[10px]"
												onclick={() => appendVariableToken(index, 'target', token)}
											>
												{token}
											</button>
										{/each}
									</div>
									<select
										class="border-border bg-background rounded border px-2 py-1 text-xs"
										bind:value={action.targetType}
									>
										<option value="url">url</option>
										<option value="file">file</option>
										<option value="folder">folder</option>
										<option value="app">app</option>
									</select>
								</div>
							{:else if action.kind === 'hud'}
								<input
									class="border-border bg-background w-full rounded border px-2 py-1 text-xs"
									bind:value={action.hudTitle}
									placeholder="HUD title"
								/>
								<div class="mt-1 flex flex-wrap gap-1">
									{#each quickVariableTokens as token (token)}
										<button
											class="border-border bg-card hover:bg-accent rounded border px-1.5 py-0.5 text-[10px]"
											onclick={() => appendVariableToken(index, 'hudTitle', token)}
										>
											{token}
										</button>
									{/each}
								</div>
							{:else if action.kind === 'flareCommand'}
								<div class="grid grid-cols-2 gap-2">
									<input
										class="border-border bg-background col-span-2 rounded border px-2 py-1 text-xs"
										bind:value={action.flareCommandId}
										placeholder="Command id"
									/>
									<textarea
										class="border-border bg-background col-span-2 min-h-[72px] rounded border px-2 py-1 font-mono text-xs"
										bind:value={action.flareArgsJson}
									></textarea>
								</div>
							{:else if action.kind === 'window'}
								<select
									class="border-border bg-background rounded border px-2 py-1 text-xs"
									bind:value={action.windowCommand}
								>
									<option value="snapActiveWindow">snapActiveWindow</option>
								</select>
							{:else if action.kind === 'process'}
								<div class="grid grid-cols-2 gap-2">
									<select
										class="border-border bg-background rounded border px-2 py-1 text-xs"
										bind:value={action.processMode}
									>
										<option value="pid">killProcessByPid</option>
										<option value="port">killProcessOnPort</option>
									</select>
									{#if action.processMode === 'pid'}
										<input
											type="number"
											min="0"
											class="border-border bg-background rounded border px-2 py-1 text-xs"
											bind:value={action.processPid}
											placeholder="PID"
										/>
									{:else}
										<input
											type="number"
											min="1"
											class="border-border bg-background rounded border px-2 py-1 text-xs"
											bind:value={action.processPort}
											placeholder="Port"
										/>
									{/if}
								</div>
							{:else if action.kind === 'raw'}
								<textarea
									class="border-border bg-background min-h-[90px] w-full rounded border px-2 py-1 font-mono text-xs"
									bind:value={action.rawJson}
								></textarea>
							{/if}
						</div>
					{/each}
				</div>
			</div>

			<div class="mt-5 rounded-md border border-zinc-700 p-3">
				<div class="mb-2 flex items-center">
					<h2 class="text-sm font-semibold">Variables</h2>
					<button
						class="border-border bg-card hover:bg-accent ml-auto rounded border px-2 py-1 text-xs"
						onclick={() => (showAdvancedJson = !showAdvancedJson)}
					>
						{showAdvancedJson ? 'Hide JSON' : 'Show JSON'}
					</button>
				</div>
				<p class="text-muted-foreground mb-2 text-xs">
					Use `{'{input}'}`, `{'{clipboard}'}`, `{'{selection}'}`, `{'{date}'}`, `{'{time}'}`, `{'{download.latest.path}'}`,
					and step output references like `{'{step.step-1.stdout}'}`.
				</p>
				{#if showAdvancedJson}
					<textarea
						class="border-border bg-background min-h-[90px] w-full rounded border px-3 py-2 font-mono text-xs"
						bind:value={variablesJson}
					></textarea>
				{/if}
			</div>

			{#if validationResult}
				<div class="mt-4 rounded-md border border-sky-500/50 bg-sky-500/10 p-3 text-sm">
					<div class="mb-1 font-semibold">
						Validation: {validationResult.valid ? 'Valid' : 'Invalid'}
					</div>
					<div class="mb-2 text-xs">Risk: {validationResult.riskLevel}</div>
					{#if validationResult.errors.length > 0}
						<div class="mb-1 font-medium text-red-300">Errors</div>
						<ul class="list-disc space-y-1 pl-5 text-xs text-red-200">
							{#each validationResult.errors as issue, index (index)}
								<li>{issue.path}: {issue.message}</li>
							{/each}
						</ul>
					{/if}
					{#if validationResult.warnings.length > 0}
						<div class="mt-2 mb-1 font-medium text-amber-300">Warnings</div>
						<ul class="list-disc space-y-1 pl-5 text-xs text-amber-200">
							{#each validationResult.warnings as issue, index (index)}
								<li>{issue.path}: {issue.message}</li>
							{/each}
						</ul>
					{/if}
				</div>
			{/if}

			<div class="mt-6 border-t border-zinc-700 pt-4">
				<h2 class="mb-2 text-base font-semibold">Run History</h2>
				{#if runError}
					<div
						class="mb-2 rounded-md border border-red-500/50 bg-red-500/10 px-3 py-2 text-xs text-red-200"
					>
						{bounded(runError)}
					</div>
				{/if}
				{#if isLoadingRuns}
					<div class="text-muted-foreground text-sm">Loading runs...</div>
				{:else if runs.length === 0}
					<div class="text-muted-foreground text-sm">No runs yet.</div>
				{:else}
					<div class="max-h-52 overflow-y-auto rounded-md border border-zinc-700">
						{#each runs as run (run.id)}
							<div class="border-border flex items-center gap-3 border-b px-3 py-2 text-xs">
								<div class="min-w-24 font-medium">{statusChip(run.status)}</div>
								<div class="bg-muted rounded px-1.5 py-0.5">
									{triggerSourceLabel(run.triggerSource)}
								</div>
								<div class="text-muted-foreground flex-1">{formatDate(run.startedAt)}</div>
								<button
									class="border-border bg-card hover:bg-accent rounded border px-2 py-1"
									onclick={() => openRun(run.id)}>Details</button
								>
								{#if run.status === 'running'}
									<button
										class="rounded border border-amber-600 bg-amber-700 px-2 py-1 text-white hover:bg-amber-600"
										onclick={() => cancelRun(run.id)}
									>
										Cancel
									</button>
								{/if}
							</div>
						{/each}
					</div>
				{/if}
			</div>

			{#if selectedRun}
				<div class="mt-4 rounded-md border border-zinc-700 p-3">
					<div class="mb-2 text-sm font-semibold">
						Run {selectedRun.id.slice(0, 8)} • {statusChip(selectedRun.status)}
					</div>
					<div class="text-muted-foreground mb-2 text-xs">
						Source: {triggerSourceLabel(selectedRun.triggerSource)} · {formatDate(
							selectedRun.startedAt
						)}
					</div>
					{#if selectedRun.errorMessage}
						<div class="mb-2 rounded bg-red-900/40 px-2 py-1 text-xs text-red-200">
							{bounded(selectedRun.errorMessage)}
						</div>
					{/if}
					<div class="space-y-2">
						{#each selectedRun.steps as step (step.id)}
							<div class="rounded border border-zinc-800 px-2 py-1 text-xs">
								<div class="mb-1 font-medium">
									#{step.actionIndex + 1} • {statusChip(step.status)} • {step.actionType}{step.exitCode ===
									null
										? ''
										: ` • exit ${step.exitCode}`}
								</div>
								{#if step.stdout}
									<pre
										class="overflow-x-auto text-[11px] break-all whitespace-pre-wrap opacity-90">{bounded(
											step.stdout,
											2000
										)}</pre>
								{/if}
								{#if step.stderr}
									<pre
										class="overflow-x-auto text-[11px] break-all whitespace-pre-wrap text-amber-200">{bounded(
											step.stderr,
											2000
										)}</pre>
								{/if}
								{#if step.errorMessage}
									<div class="text-[11px] text-red-300">{bounded(step.errorMessage)}</div>
								{/if}
							</div>
						{/each}
					</div>
				</div>
			{/if}
		</section>
	</div>
</main>
