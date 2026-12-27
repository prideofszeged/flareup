import { invoke } from '@tauri-apps/api/core';

export type RunStatus = 'queued' | 'running' | 'succeeded' | 'failed' | 'cancelled' | 'timedOut';
export type FailurePolicy = 'stop' | 'continue' | 'ask';

export type AutomationAction = {
	id: string;
	actionType: unknown;
};

export type AutomationInput = {
	name: string;
	description: string | null;
	icon: string | null;
	enabled: boolean;
	trusted: boolean;
	trigger: unknown;
	actions: AutomationAction[];
	variables: unknown[];
	failurePolicy: FailurePolicy;
};

export type Automation = AutomationInput & {
	id: string;
	createdAt: string;
	updatedAt: string;
	lastRunAt: string | null;
	lastRunStatus: RunStatus | null;
};

export type AutomationSummary = {
	id: string;
	updatedAt: string;
	name: string;
	description: string | null;
	icon: string | null;
	enabled: boolean;
	trusted: boolean;
	triggerType: string;
	triggerSummary: string;
	triggerError?: string | null;
	actionCount: number;
	lastRunAt: string | null;
	lastRunStatus: RunStatus | null;
};

export type AutomationRunStep = {
	id: string;
	runId: string;
	actionId: string;
	actionIndex: number;
	actionType: string;
	status: RunStatus;
	exitCode: number | null;
	startedAt: string;
	finishedAt: string | null;
	durationMs: number | null;
	stdout: string | null;
	stderr: string | null;
	errorMessage: string | null;
};

export type AutomationRun = {
	id: string;
	automationId: string;
	triggerSource: string;
	status: RunStatus;
	startedAt: string;
	finishedAt: string | null;
	durationMs: number | null;
	errorMessage: string | null;
	steps: AutomationRunStep[];
};

export type AutomationRunSummary = {
	id: string;
	automationId: string;
	triggerSource: string;
	status: RunStatus;
	startedAt: string;
	finishedAt: string | null;
	durationMs: number | null;
	errorMessage: string | null;
};

export type AutomationValidationIssue = {
	path: string;
	message: string;
};

export type AutomationValidationResult = {
	valid: boolean;
	errors: AutomationValidationIssue[];
	warnings: AutomationValidationIssue[];
	riskLevel: 'safe' | 'risky' | 'dangerous';
};

export type AutomationPreviewSamples = {
	input?: string;
	clipboard?: string;
	selection?: string;
	latestDownloadPath?: string;
};

export type AutomationPreviewField = {
	path: string;
	label: string;
	value: string;
	unresolved: string[];
};

export type AutomationPreviewStep = {
	id: string;
	effect: string;
	riskLevel: 'safe' | 'risky' | 'dangerous';
	requiresConfirmation: boolean;
	fields: AutomationPreviewField[];
};

export type AutomationPreviewResult = {
	validation: AutomationValidationResult;
	steps: AutomationPreviewStep[];
};

class AutomationsStore {
	automations = $state<AutomationSummary[]>([]);
	isLoading = $state(false);
	error = $state<string | null>(null);

	async fetchAutomations() {
		this.isLoading = true;
		this.error = null;
		try {
			this.automations = await invoke<AutomationSummary[]>('automation_list');
		} catch (error) {
			this.error = error instanceof Error ? error.message : String(error);
			console.error('[AutomationsStore] Failed to fetch automations:', error);
		} finally {
			this.isLoading = false;
		}
	}

	get(id: string) {
		return invoke<Automation>('automation_get', { id });
	}

	create(input: AutomationInput) {
		return invoke<Automation>('automation_create', { input });
	}

	update(id: string, input: AutomationInput) {
		return invoke<Automation>('automation_update', { id, input });
	}

	delete(id: string) {
		return invoke<void>('automation_delete', { id });
	}

	duplicate(id: string) {
		return invoke<Automation>('automation_duplicate', { id });
	}

	setEnabled(id: string, enabled: boolean) {
		return invoke<void>('automation_set_enabled', { id, enabled });
	}

	retryTrigger(id: string, revision: string) {
		return invoke<void>('automation_retry_trigger', { id, revision });
	}

	runNow(id: string, input: string | null, revision: string) {
		return invoke<AutomationRun>('automation_run_now', { id, input, revision });
	}

	cancelRun(runId: string) {
		return invoke<void>('automation_cancel_run', { runId });
	}

	getRuns(automationId: string, limit = 50) {
		return invoke<AutomationRunSummary[]>('automation_get_runs', {
			automationId,
			limit
		});
	}

	getRun(runId: string) {
		return invoke<AutomationRun>('automation_get_run', { runId });
	}

	validate(input: AutomationInput) {
		return invoke<AutomationValidationResult>('automation_validate', { input });
	}

	preview(input: AutomationInput, samples: AutomationPreviewSamples) {
		return invoke<AutomationPreviewResult>('automation_preview', { input, samples });
	}

	export(ids: string[]) {
		return invoke<string>('automation_export', { ids });
	}

	import(payload: string, trust = false) {
		return invoke<AutomationSummary[]>('automation_import', { payload, trust });
	}
}

export const automationsStore = new AutomationsStore();

export function automationToInput(automation: Automation): AutomationInput {
	return {
		name: automation.name,
		description: automation.description,
		icon: automation.icon,
		enabled: automation.enabled,
		trusted: automation.trusted,
		trigger: automation.trigger,
		actions: automation.actions,
		variables: automation.variables,
		failurePolicy: automation.failurePolicy
	};
}
