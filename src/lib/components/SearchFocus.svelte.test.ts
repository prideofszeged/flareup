import { mockedCore } from '$lib/__mocks__/tauri.mock';
import { focusManager } from '$lib/focus.svelte';
import { viewManager } from '$lib/viewManager.svelte';
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { tick } from 'svelte';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import HeaderInput from './HeaderInput.svelte';
import ProcessManager from './ProcessManager.svelte';
import QuickKill from './QuickKill.svelte';

vi.mock('$lib/viewManager.svelte', () => ({ viewManager: { showCommandPalette: vi.fn() } }));

const apps = [
	{ pid: 11, windowId: 'a', title: 'Editor', className: 'editor' },
	{ pid: 22, windowId: 'b', title: 'Browser', className: 'firefox' }
];

beforeEach(() => {
	vi.clearAllMocks();
	mockedCore.invoke.mockImplementation(async (command) => (command === 'list_windows' ? apps : []));
});

afterEach(() => {
	cleanup();
	focusManager.reset();
});

describe('Keyboard focus when switching views', () => {
	it('accepts typing as Quick Kill opens, even before the window list arrives', async () => {
		const user = userEvent.setup();
		const palette = render(HeaderInput, { autofocus: true });
		expect(screen.getByRole('textbox')).toHaveFocus();
		palette.unmount();

		let resolveWindows!: (value: typeof apps) => void;
		mockedCore.invoke.mockReturnValueOnce(
			new Promise<typeof apps>((resolve) => {
				resolveWindows = resolve;
			})
		);
		render(QuickKill);
		const search = screen.getByRole('textbox', { name: 'Search applications' });
		expect(search).toHaveFocus();
		await user.keyboard('fire');
		expect(search).toHaveValue('fire');
		resolveWindows(apps);
		expect(await screen.findByText('Browser')).toBeInTheDocument();
		expect(screen.queryByText('Editor')).not.toBeInTheDocument();
		expect(search).toHaveFocus();
		await user.keyboard('{Escape}');
		expect(viewManager.showCommandPalette).toHaveBeenCalledOnce();
		expect(mockedCore.invoke).not.toHaveBeenCalledWith('process_kill', expect.anything());
	});

	it('recovers a lost caret on activation without stealing focus from a chosen control', async () => {
		render(QuickKill);
		const search = screen.getByRole('textbox');
		const button = (await screen.findAllByRole('button', { name: 'Quit' }))[0];
		search.blur();
		window.dispatchEvent(new Event('focus'));
		await tick();
		expect(search).toHaveFocus();
		button.focus();
		window.dispatchEvent(new Event('focus'));
		document.dispatchEvent(new Event('visibilitychange'));
		await tick();
		expect(button).toHaveFocus();
		button.blur();
		document.dispatchEvent(new Event('visibilitychange'));
		await tick();
		expect(search).toHaveFocus();
	});

	it('respects nested menu scopes and restores header search after out-of-order cleanup', async () => {
		const closeMenu = focusManager.trackScope('menu', true);
		const closeChild = focusManager.trackScope('child', true);
		render(HeaderInput, { autofocus: true });
		const search = screen.getByRole('textbox');
		closeMenu?.();
		window.dispatchEvent(new Event('focus'));
		await tick();
		expect(search).not.toHaveFocus();
		closeChild?.();
		await tick();
		expect(search).toHaveFocus();
	});

	it('leaves focus on a secondary editor when explicitly reopening a view', async () => {
		render(HeaderInput, { autofocus: true, recoverOnBlur: true });
		const editor = document.createElement('textarea');
		document.body.append(editor);
		try {
			editor.focus();
			window.dispatchEvent(new Event('flareup:activate'));
			await new Promise(requestAnimationFrame);
			await tick();
			expect(editor).toHaveFocus();
		} finally {
			editor.remove();
		}
	});

	it('does not override a new selection made while the launcher is reopening', async () => {
		render(QuickKill);
		const quit = (await screen.findAllByRole('button', { name: 'Quit' }))[0];
		window.dispatchEvent(new Event('flareup:activate'));
		quit.focus();
		await new Promise(requestAnimationFrame);
		await tick();
		expect(quit).toHaveFocus();
	});

	it('only acts on an intentional Enter from search, using the highlighted app', async () => {
		const user = userEvent.setup();
		render(QuickKill);
		await screen.findByText('Browser');
		const search = screen.getByRole('textbox');
		await fireEvent.keyDown(window, { key: 'Enter' });
		await fireEvent.keyDown(search, { key: 'Enter', repeat: true });
		await fireEvent.keyDown(search, { key: 'Enter', isComposing: true });
		expect(mockedCore.invoke).not.toHaveBeenCalledWith('process_kill', expect.anything());
		await user.keyboard('{ArrowDown}{Enter}');
		expect(mockedCore.invoke.mock.calls.filter(([cmd]) => cmd === 'process_kill')).toEqual([
			['process_kill', { pid: 22, signal: 'soft' }]
		]);
	});

	it('does not also quit the selected row when pressing Enter on a Force button', async () => {
		const user = userEvent.setup();
		render(QuickKill);
		const force = await screen.findAllByRole('button', { name: 'Force' });
		force[1].focus();
		await user.keyboard('{Enter}');
		expect(mockedCore.invoke.mock.calls.filter(([cmd]) => cmd === 'process_kill')).toEqual([
			['process_kill', { pid: 22, signal: 'hard' }]
		]);
	});

	it('focuses Process Manager again after returning from Ports and closing its dialog', async () => {
		const user = userEvent.setup();
		render(ProcessManager);
		expect(screen.getByRole('textbox')).toHaveFocus();
		await user.keyboard('{Tab}');
		expect(screen.queryByRole('textbox')).not.toBeInTheDocument();
		await user.keyboard('{Tab}');
		const search = screen.getByRole('textbox');
		expect(search).toHaveFocus();
		await user.keyboard('term{Control>}k{/Control}');
		const port = screen.getByRole('spinbutton');
		expect(port).toHaveFocus();
		window.dispatchEvent(new Event('flareup:activate'));
		await new Promise(requestAnimationFrame);
		expect(port).toHaveFocus();
		port.blur();
		window.dispatchEvent(new Event('focus'));
		await tick();
		expect(port).toHaveFocus();
		await user.keyboard('{Escape}');
		expect(search).toHaveFocus();
		expect(search).toHaveValue('term');
		expect(viewManager.showCommandPalette).not.toHaveBeenCalled();

		const trigger = screen.getByRole('button', { name: 'Kill Port' });
		await user.click(trigger);
		expect(screen.getByRole('spinbutton')).toHaveFocus();
		await user.click(screen.getByRole('button', { name: 'Cancel' }));
		expect(trigger).toHaveFocus();
	});

	it('routes typing and Enter to the port dialog exactly once', async () => {
		const user = userEvent.setup();
		render(ProcessManager);
		await user.keyboard('{Control>}k{/Control}3000{Enter}');
		await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument());
		expect(mockedCore.invoke.mock.calls.filter(([cmd]) => cmd.includes('kill'))).toEqual([
			['port_kill_process', { port: 3000, signal: 'soft' }]
		]);
		expect(screen.getByRole('textbox')).toHaveFocus();
	});
});
