import '$lib/__mocks__/tauri.mock';
import { focusManager } from '$lib/focus.svelte';
import { sidecarService } from '$lib/sidecar.svelte';
import { uiStore } from '$lib/ui.svelte';
import { cleanup, render, screen, waitFor } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { tick } from 'svelte';
import { afterEach, expect, it, vi } from 'vitest';
import PluginRunner from './PluginRunner.svelte';

vi.mock('$lib/sidecar.svelte', () => ({ sidecarService: { dispatchEvent: vi.fn() } }));

function open() {
	uiStore.setCurrentRunningPlugin({
		pluginName: 'coffee-linux',
		pluginTitle: 'Coffee Linux',
		pluginSlug: 'coffee-linux',
		pluginPath: '/plugins/coffee-linux/coffee.js',
		commandName: 'coffee',
		title: 'Caffeinate',
		mode: 'view'
	});
	return render(PluginRunner, { onPopView: vi.fn(), onToastAction: vi.fn() });
}

async function root(type: 'List' | 'Form' = 'List') {
	uiStore.applyCommands([
		{
			type: 'CREATE_INSTANCE',
			payload: { id: 1, type, props: { searchBarPlaceholder: 'Type a duration' } }
		},
		{ type: 'APPEND_CHILD', payload: { parentId: 'root', childId: 1 } }
	]);
	await tick();
}

afterEach(() => {
	cleanup();
	uiStore.resetForNewPlugin();
	uiStore.setCurrentRunningPlugin(null);
	focusManager.reset();
	vi.clearAllMocks();
});

it('preserves typing across the first extension render without running a default action', async () => {
	const user = userEvent.setup();
	open();
	const input = screen.getByRole('textbox');
	expect(input).toHaveFocus();
	await user.keyboard('47{Enter}');
	expect(sidecarService.dispatchEvent).not.toHaveBeenCalled();
	await root();
	expect(screen.getByPlaceholderText('Type a duration')).toBe(input);
	expect(input).toHaveFocus();
	await user.keyboard('m');
	expect(input).toHaveValue('47m');
	expect(sidecarService.dispatchEvent).toHaveBeenLastCalledWith('dispatch-event', {
		instanceId: 1,
		handlerName: 'onSearchTextChange',
		args: ['47m']
	});
});

it('recovers a lost caret while FlareUp stays active and respects deliberate focus changes', async () => {
	await root();
	const view = open();
	const input = screen.getByRole('textbox');
	input.blur();
	await waitFor(() => expect(input).toHaveFocus());
	const back = screen.getAllByRole('button')[0];
	back.focus();
	await new Promise(requestAnimationFrame);
	await tick();
	expect(back).toHaveFocus();
	view.unmount();
});

it('does not forward pending search text to a form', async () => {
	const user = userEvent.setup();
	open();
	await user.keyboard('47');
	await root('Form');
	expect(screen.queryByRole('textbox')).toBeNull();
	expect(sidecarService.dispatchEvent).not.toHaveBeenCalled();
	await root();
	expect(screen.getByRole('textbox')).toHaveValue('');
});

it('leaves another control alone when the menu arrives and cancels recovery on close', async () => {
	const view = open();
	const input = screen.getByRole('textbox');
	const back = screen.getAllByRole('button')[0];
	back.focus();
	await root();
	await new Promise(requestAnimationFrame);
	await tick();
	expect(back).toHaveFocus();
	input.focus();
	input.blur();
	view.unmount();
	const focus = vi.spyOn(input, 'focus');
	await new Promise(requestAnimationFrame);
	await tick();
	expect(focus).not.toHaveBeenCalled();
});
