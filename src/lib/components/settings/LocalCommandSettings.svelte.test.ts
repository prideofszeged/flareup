import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import LocalCommandSettings from './LocalCommandSettings.svelte';

const invoke = vi.hoisted(() => vi.fn());
const writeText = vi.hoisted(() => vi.fn().mockResolvedValue(undefined));
const settingsStore = vi.hoisted(() => ({
	settings: { localCommandApprovals: {} as Record<string, string> },
	updateSetting: vi.fn(async (key: string, value: Record<string, string>) => {
		settingsStore.settings.localCommandApprovals = value;
	})
}));
vi.mock('@tauri-apps/api/core', () => ({ invoke }));
vi.mock('@tauri-apps/plugin-clipboard-manager', () => ({ writeText }));
vi.mock('$lib/settings.svelte', () => ({ settingsStore }));

describe('LocalCommandSettings', () => {
	beforeEach(() => {
		cleanup();
		vi.clearAllMocks();
		settingsStore.settings.localCommandApprovals = {};
		settingsStore.updateSetting.mockImplementation(async (_key, value) => {
			settingsStore.settings.localCommandApprovals = value;
		});
		invoke.mockResolvedValue([
			{ id: 'app:voice-desk', name: 'VoiceDesk', kind: 'application', revision: 'r1' },
			{ id: 'workflow:cleanup', name: 'Cleanup', kind: 'workflow', revision: 'r2' }
		]);
	});

	afterEach(cleanup);

	it('loads, filters, and individually approves a catalog command', async () => {
		render(LocalCommandSettings);
		await screen.findByText('VoiceDesk');
		await fireEvent.click(screen.getByRole('button', { name: 'Approve VoiceDesk' }));
		await waitFor(() =>
			expect(settingsStore.settings.localCommandApprovals['app:voice-desk']).toBe('r1')
		);

		await fireEvent.input(screen.getByRole('textbox', { name: 'Search local commands' }), {
			target: { value: 'cleanup' }
		});
		expect(screen.getByText('Cleanup')).toBeInTheDocument();
		expect(screen.queryByText('VoiceDesk')).not.toBeInTheDocument();
	});

	it('shows and lets the user revoke saved approvals for removed commands', async () => {
		settingsStore.settings.localCommandApprovals = { 'gone:command': 'old-revision' };
		render(LocalCommandSettings);
		await screen.findByText('Stale approvals');
		await fireEvent.click(screen.getByRole('button', { name: 'Revoke gone:command' }));
		await waitFor(() => expect(settingsStore.settings.localCommandApprovals).toEqual({}));
	});

	it('reports save failures and preserves the prior approvals', async () => {
		settingsStore.settings.localCommandApprovals = { 'app:voice-desk': 'r1' };
		settingsStore.updateSetting.mockRejectedValueOnce(new Error('disk unavailable'));
		render(LocalCommandSettings);
		await screen.findByText('VoiceDesk');
		await fireEvent.click(screen.getByRole('button', { name: 'Revoke VoiceDesk' }));
		await screen.findByRole('alert');
		expect(settingsStore.settings.localCommandApprovals).toEqual({ 'app:voice-desk': 'r1' });
	});
});
