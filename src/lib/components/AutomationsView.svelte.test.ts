import { render, screen, cleanup, waitFor, fireEvent } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { describe, it, expect, vi, beforeEach } from 'vitest';
import AutomationsView from './AutomationsView.svelte';

vi.mock('$lib/apps.svelte', () => ({ appsStore: { apps: [] } }));

const mockWriteText = vi.fn(async (text?: string) => text);
vi.mock('@tauri-apps/plugin-clipboard-manager', () => ({
	writeText: ((text: string) => mockWriteText(text)) as unknown as () => Promise<void>
}));

vi.mock('@tauri-apps/api/event', () => ({
	listen: vi.fn(async () => () => {})
}));

const store = vi.hoisted(() => ({
	automations: [
		{
			id: 'auto-1',
			name: 'Morning Setup',
			description: 'Open daily tools',
			icon: null,
			enabled: true,
			trusted: true,
			triggerType: 'typed',
			triggerSummary: 'Alias: morning',
			actionCount: 2,
			lastRunAt: null,
			lastRunStatus: null
		}
	],
	isLoading: false,
	error: null,
	fetchAutomations: vi.fn(async function () {
		return;
	}),
	get: vi.fn(async (id: string) => ({
		id,
		name: 'Morning Setup',
		description: 'Open daily tools',
		icon: null,
		enabled: true,
		trusted: true,
		trigger: { typed: { alias: 'morning' } },
		actions: [{ id: 'step-1', actionType: { hud: { title: 'done' } } }],
		variables: [],
		failurePolicy: 'stop',
		createdAt: new Date().toISOString(),
		updatedAt: new Date().toISOString(),
		lastRunAt: null,
		lastRunStatus: null
	})),
	create: vi.fn(),
	update: vi.fn(),
	delete: vi.fn(),
	duplicate: vi.fn(),
	setEnabled: vi.fn(),
	retryTrigger: vi.fn(),
	runNow: vi.fn(),
	cancelRun: vi.fn(),
	getRuns: vi.fn(async () => []),
	getRun: vi.fn(),
	validate: vi.fn(async () => ({ valid: true, errors: [], warnings: [], riskLevel: 'safe' })),
	export: vi.fn(async () => '{"schemaVersion":1,"automations":[]}'),
	import: vi.fn(async () => [])
}));

vi.mock('$lib/automations.svelte', () => ({
	automationsStore: store,
	automationToInput: (automation: {
		name: string;
		description: string | null;
		icon: string | null;
		enabled: boolean;
		trusted: boolean;
		trigger: unknown;
		actions: unknown[];
		variables: unknown[];
		failurePolicy: 'stop' | 'continue' | 'ask';
	}) => ({
		name: automation.name,
		description: automation.description,
		icon: automation.icon,
		enabled: automation.enabled,
		trusted: automation.trusted,
		trigger: automation.trigger,
		actions: automation.actions,
		variables: automation.variables,
		failurePolicy: automation.failurePolicy
	})
}));

describe('AutomationsView.svelte', () => {
	const user = userEvent.setup();

	beforeEach(() => {
		cleanup();
		vi.clearAllMocks();
		store.automations = [
			{
				id: 'auto-1',
				name: 'Morning Setup',
				description: 'Open daily tools',
				icon: null,
				enabled: true,
				trusted: true,
				triggerType: 'typed',
				triggerSummary: 'Alias: morning',
				actionCount: 2,
				lastRunAt: null,
				lastRunStatus: null
			}
		];
	});

	it.each([
		['schedule-interval', { interval: { seconds: 125 } }],
		['schedule-daily', { daily: { time: '11:37' } }],
		['schedule-weekly', { weekly: { dayOfWeek: 4, time: '15:24' } }]
	] as const)(
		'preserves the native %s trigger when reopening and saving',
		async (kind, schedule) => {
			const trigger = { schedule: { schedule } };
			const saved = { ...(await store.get('auto-1')), trigger };
			(store.get as ReturnType<typeof vi.fn>).mockResolvedValueOnce(saved);
			store.update.mockResolvedValueOnce(saved);
			render(AutomationsView, { onBack: vi.fn() });
			await screen.findByDisplayValue('Morning Setup');
			expect(screen.getByRole('option', { name: 'Manual' }).closest('select')).toHaveValue(kind);
			await user.click(screen.getByRole('button', { name: 'Save' }));
			await waitFor(() =>
				expect(store.update).toHaveBeenCalledWith('auto-1', expect.objectContaining({ trigger }))
			);
		}
	);

	it('surfaces a startup shortcut conflict and retries without toggling or saving the workflow', async () => {
		Object.assign(store.automations[0], {
			triggerType: 'hotkey',
			triggerSummary: 'Ctrl+Alt+J',
			updatedAt: 'saved-v1',
			triggerError: 'Shortcut is occupied'
		});
		render(AutomationsView, { onBack: vi.fn() });
		expect(await screen.findByRole('alert')).toHaveTextContent('Shortcut is occupied');
		await user.click(screen.getByRole('button', { name: 'Retry trigger' }));
		await waitFor(() => expect(store.retryTrigger).toHaveBeenCalledWith('auto-1', 'saved-v1'));
		expect(store.setEnabled).not.toHaveBeenCalled();
		expect(store.update).not.toHaveBeenCalled();
		expect(store.fetchAutomations).toHaveBeenCalledTimes(2);
	});

	it('hides credentials in run errors, step errors and output before truncating', async () => {
		const run = {
			id: 'run-1234',
			triggerSource: 'manual',
			startedAt: '2026-12-26T09:00:00Z',
			status: 'failed'
		};
		(store.getRuns as ReturnType<typeof vi.fn>).mockResolvedValueOnce([run]);
		store.getRun.mockResolvedValueOnce({
			...run,
			errorMessage: 'GITHUB_TOKEN=hiddenA access_token=hiddenB',
			steps: [
				{
					id: 's1',
					actionIndex: 0,
					actionType: 'shell',
					status: 'failed',
					exitCode: 7,
					stdout: 'AWS_SECRET_ACCESS_KEY=hiddenC {"token":"hiddenD","safe":"visible"}',
					stderr: 'password=\'hiddenE and spaces\' client_secret="hiddenF, with spaces"',
					errorMessage: 'Bearer hiddenG\napi-key=hiddenH token=hiddenI'
				}
			]
		});
		render(AutomationsView, { onBack: vi.fn() });
		await user.click(await screen.findByRole('button', { name: 'Details' }));
		await screen.findByText(/exit 7/);
		const output = document.body.textContent ?? '';
		expect(output).not.toMatch(/hidden[A-I]|and spaces|with spaces/);
		expect(output).toContain('"token":"[redacted]","safe":"visible"');
		expect(output.match(/\[redacted\]/g)).toHaveLength(9);
	});

	it('offers a choice when the draft changed and runs only the saved version when requested', async () => {
		render(AutomationsView, { onBack: vi.fn() });
		await waitFor(() => expect(store.get).toHaveBeenCalledWith('auto-1'));
		await user.clear(screen.getByLabelText('Name'));
		await user.type(screen.getByLabelText('Name'), 'Changed draft');
		await user.click(screen.getByRole('button', { name: 'Run saved' }));
		expect(
			await screen.findByText('The draft has unsaved changes. Choose which version to run.')
		).toBeInTheDocument();
		await user.click(screen.getByRole('button', { name: 'Run saved version' }));
		await waitFor(() =>
			expect(store.runNow).toHaveBeenCalledWith('auto-1', null, expect.any(String))
		);
		expect(store.update).not.toHaveBeenCalled();
	});

	it('runs exactly the revision returned by Save and run', async () => {
		const saved = { ...(await store.get('auto-1')), name: 'New title', updatedAt: 'new-revision' };
		store.get.mockClear();
		render(AutomationsView, { onBack: vi.fn() });
		await waitFor(() => expect(store.get).toHaveBeenCalledWith('auto-1'));
		await user.clear(screen.getByLabelText('Name'));
		await user.type(screen.getByLabelText('Name'), 'New title');
		store.update.mockResolvedValueOnce(saved);
		store.get.mockResolvedValueOnce(saved);
		await user.click(screen.getByRole('button', { name: 'Run saved' }));
		await user.click(await screen.findByRole('button', { name: 'Save and run' }));
		await waitFor(() => expect(store.runNow).toHaveBeenCalledWith('auto-1', null, 'new-revision'));
		expect(store.runNow).toHaveBeenCalledTimes(1);
	});

	it('does not run when saving the changed draft fails', async () => {
		(store.update as ReturnType<typeof vi.fn>).mockRejectedValueOnce(new Error('save failed'));
		render(AutomationsView, { onBack: vi.fn() });
		await waitFor(() => expect(store.get).toHaveBeenCalledWith('auto-1'));
		await user.clear(screen.getByLabelText('Name'));
		await user.type(screen.getByLabelText('Name'), 'Changed draft');
		await user.click(screen.getByRole('button', { name: 'Run saved' }));
		await user.click(await screen.findByRole('button', { name: 'Save and run' }));
		await screen.findByText('save failed');
		expect(store.runNow).not.toHaveBeenCalled();
	});

	it('renders automation list and editor for selected automation', async () => {
		render(AutomationsView, {
			onBack: vi.fn()
		});

		expect(await screen.findByText('Morning Setup')).toBeInTheDocument();
		expect(await screen.findByText('Run History')).toBeInTheDocument();
		expect(screen.getByPlaceholderText('Search automations...')).toHaveFocus();
		await waitFor(() => expect(store.get).toHaveBeenCalledWith('auto-1'));
		expect(screen.getByRole('button', { name: 'Save' })).toBeInTheDocument();
	});

	it('restores focus to the search input when the window regains focus', async () => {
		render(AutomationsView, {
			onBack: vi.fn()
		});

		const searchInput =
			await screen.findByPlaceholderText<HTMLInputElement>('Search automations...');
		searchInput.blur();
		expect(searchInput).not.toHaveFocus();

		await fireEvent(window, new Event('focus'));

		await waitFor(() => expect(searchInput).toHaveFocus());
	});

	it('exports selected automation and copies payload to clipboard', async () => {
		render(AutomationsView, {
			onBack: vi.fn()
		});

		await waitFor(() => expect(store.get).toHaveBeenCalledWith('auto-1'));
		const exportButton = await screen.findByRole('button', { name: 'Export' });
		await user.click(exportButton);

		expect(store.export).toHaveBeenCalledWith(['auto-1']);
		expect(mockWriteText).toHaveBeenCalledWith('{"schemaVersion":1,"automations":[]}');
		expect(await screen.findByText(/Exported "Morning Setup"/)).toBeInTheDocument();
	});

	it('shows validation issues when draft validation fails', async () => {
		(store.validate as ReturnType<typeof vi.fn>).mockResolvedValueOnce({
			valid: false,
			errors: [{ path: 'actions[0].command', message: 'Shell command is required' }],
			warnings: [{ path: 'trigger.hotkey', message: 'Hotkey conflicts with existing command' }],
			riskLevel: 'dangerous'
		});

		render(AutomationsView, {
			onBack: vi.fn()
		});

		await waitFor(() => expect(store.get).toHaveBeenCalledWith('auto-1'));
		await user.click(screen.getByRole('button', { name: 'Validate' }));

		expect(store.validate).toHaveBeenCalledTimes(1);
		expect(await screen.findByText('Validation: Invalid')).toBeInTheDocument();
		expect(
			screen.getByText(/actions\[0\]\.command: Shell command is required/)
		).toBeInTheDocument();
		expect(
			screen.getByText(/trigger\.hotkey: Hotkey conflicts with existing command/)
		).toBeInTheDocument();
	});

	it('imports automation JSON and reports imported count', async () => {
		(store.import as ReturnType<typeof vi.fn>).mockResolvedValueOnce([
			{
				id: 'auto-2',
				name: 'Imported One',
				description: null,
				icon: null,
				enabled: false,
				trusted: false,
				triggerType: 'manual',
				triggerSummary: 'Manual',
				actionCount: 1,
				lastRunAt: null,
				lastRunStatus: null
			}
		]);

		render(AutomationsView, {
			onBack: vi.fn()
		});

		await waitFor(() => expect(store.get).toHaveBeenCalledWith('auto-1'));
		await user.click(screen.getByRole('button', { name: 'Import' }));
		await user.click(
			screen.getByPlaceholderText('Paste export payload here, then click "Import JSON"')
		);
		await user.paste('{"schemaVersion":1,"automations":[]}');
		await user.click(screen.getByRole('button', { name: 'Import JSON' }));

		expect(store.import).toHaveBeenCalledWith('{"schemaVersion":1,"automations":[]}', false);
		await waitFor(() => expect(store.get).toHaveBeenCalledWith('auto-2'));
	});

	it('keeps action ids unique after removing and adding actions', async () => {
		(store.update as ReturnType<typeof vi.fn>).mockResolvedValueOnce({
			id: 'auto-1',
			name: 'Morning Setup'
		});

		render(AutomationsView, {
			onBack: vi.fn()
		});

		await waitFor(() => expect(store.get).toHaveBeenCalledWith('auto-1'));
		await user.click(screen.getByRole('button', { name: 'Add' }));
		await user.click(screen.getByRole('button', { name: 'Add' }));

		const removeButtons = screen.getAllByRole('button', { name: 'Remove' });
		await user.click(removeButtons[1]);
		await user.click(screen.getByRole('button', { name: 'Add' }));
		await user.click(screen.getByRole('button', { name: 'Save' }));

		expect(store.update).toHaveBeenCalledTimes(1);
		const [, payload] = (store.update as ReturnType<typeof vi.fn>).mock.calls[0];
		const actionIds = payload.actions.map((action: { id: string }) => action.id);
		expect(new Set(actionIds).size).toBe(actionIds.length);
	});
});
