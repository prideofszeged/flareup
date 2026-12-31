<script lang="ts">
	import { Input, type InputProps } from '$lib/components/ui/input';
	import { focusManager, focusPrimary } from '$lib/focus.svelte';
	import { cn } from '$lib/utils';

	let {
		value = $bindable(),
		ref = $bindable(null),
		autofocus,
		recoverOnBlur = false,
		class: className,
		...rest
	}: InputProps & { recoverOnBlur?: boolean } = $props();

	$effect(() => {
		if (autofocus && ref instanceof HTMLInputElement && focusManager.activeScope === 'main-input') {
			return focusPrimary(ref, recoverOnBlur).destroy;
		}
	});
</script>

<Input
	type="text"
	class={cn(
		'h-15 w-full rounded-none border-none !bg-transparent px-4 pr-0 !text-lg shadow-none focus-visible:ring-0 focus-visible:ring-offset-0',
		className
	)}
	bind:ref
	bind:value
	{...rest}
	onkeydown={(e) => {
		// Call parent handler first to allow it to prevent default
		rest.onkeydown?.(e);

		// Only handle Escape if not already handled
		if (!e.defaultPrevented && e.key === 'Escape' && value) {
			e.preventDefault();
			value = '';
		}
	}}
/>
