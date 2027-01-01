import { render, screen, cleanup } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { it, expect, vi, afterEach } from 'vitest';
import Checkbox from './Checkbox.svelte';

afterEach(cleanup);
it('registers an unchecked field and submits its boolean value after a click', async () => {
	const register = vi.fn();
	const onDispatch = vi.fn();
	const uiTree = new Map([
		[
			1,
			{
				id: 1,
				type: 'Form.Checkbox',
				props: { id: 'tracking', label: 'Add tracking parameters' },
				children: []
			}
		]
	]);
	render(Checkbox, {
		props: { nodeId: 1, uiTree, onDispatch },
		context: new Map([['form-context', { register }]])
	});
	const control = await screen.findByRole('checkbox', { name: 'Add tracking parameters' });
	expect(register).toHaveBeenCalledWith('tracking', false);
	await userEvent.setup().click(control);
	expect(control).toBeChecked();
	expect(onDispatch).toHaveBeenCalledWith(1, 'onChange', [true]);
	expect(register).toHaveBeenLastCalledWith('tracking', true);
});
