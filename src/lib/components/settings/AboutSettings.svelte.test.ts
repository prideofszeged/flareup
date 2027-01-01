import { mockedCore } from '$lib/__mocks__/tauri.mock';
import { render, screen, cleanup } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { describe, it, expect, afterEach, vi } from 'vitest';
import AboutSettings from './AboutSettings.svelte';

const release = { status: 'available', version: '1.10.0', size: 1048576, digest: 'a'.repeat(64) };
afterEach(() => {
	cleanup();
	vi.resetAllMocks();
});
describe('GitHub updates', () => {
	it('checks only on request, distinguishes no release and handles failures', async () => {
		const user = userEvent.setup();
		mockedCore.invoke
			.mockResolvedValueOnce({ status: 'unpublished' })
			.mockResolvedValueOnce({ status: 'current' })
			.mockRejectedValueOnce('Connection lost');
		render(AboutSettings);
		expect(mockedCore.invoke).not.toHaveBeenCalled();
		for (const message of [/No stable release/, /up to date/, /Connection lost/]) {
			await user.click(screen.getByText('Check for Updates'));
			expect(await screen.findByText(message)).toBeTruthy();
		}
	});
	it('can postpone or decline authorization without restarting', async () => {
		const user = userEvent.setup();
		mockedCore.invoke
			.mockResolvedValueOnce(release)
			.mockResolvedValueOnce(release)
			.mockRejectedValueOnce('Authorization denied');
		render(AboutSettings);
		await user.click(screen.getByText('Check for Updates'));
		await user.click(await screen.findByText('Later'));
		expect(mockedCore.invoke).toHaveBeenCalledTimes(1);
		await user.click(screen.getByText('Check for Updates'));
		await user.click(await screen.findByText('Install 1.10.0'));
		expect(await screen.findByText('Authorization denied')).toBeTruthy();
		expect(screen.queryByText('Restart FlareUp')).toBeNull();
	});
	it('confirms only the offered version and digest, retains state and waits for restart', async () => {
		const user = userEvent.setup();
		mockedCore.invoke
			.mockResolvedValueOnce(release)
			.mockResolvedValueOnce(undefined)
			.mockResolvedValueOnce(undefined);
		const view = render(AboutSettings);
		await user.click(screen.getByText('Check for Updates'));
		expect(mockedCore.invoke).toHaveBeenCalledWith('check_github_release');
		await user.click(await screen.findByText('Install 1.10.0'));
		expect(mockedCore.invoke).toHaveBeenLastCalledWith('install_github_release', {
			version: release.version,
			digest: release.digest
		});
		view.unmount();
		render(AboutSettings);
		await user.click(await screen.findByText('Restart FlareUp'));
		expect(mockedCore.invoke).toHaveBeenLastCalledWith('restart_after_update');
	});
});
