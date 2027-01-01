<script lang="ts">
	import { getContext } from 'svelte';
	import type { UINode } from '$lib/types';
	import { useTypedNode } from '$lib/node.svelte';
	let {
		nodeId,
		uiTree,
		onDispatch
	}: {
		nodeId: number;
		uiTree: Map<number, UINode>;
		onDispatch: (instanceId: number, handlerName: string, args: unknown[]) => void;
	} = $props();
	const { props: field } = $derived.by(
		useTypedNode(() => ({ nodeId, uiTree, type: 'Form.Checkbox' }))
	);
	const { register } = getContext<{ register: (id: string, value: boolean) => void }>(
		'form-context'
	);
	let local = $state<boolean | undefined>();
	const checked = $derived(field?.value ?? local ?? field?.defaultValue ?? false);
	$effect(() => {
		if (field) register(field.id, checked);
	});
	function change(event: Event) {
		const next = (event.currentTarget as HTMLInputElement).checked;
		if (field?.value === undefined) local = next;
		onDispatch(nodeId, 'onChange', [next]);
	}
</script>

{#if field}
	<label class="flex items-center gap-2 text-sm">
		{#if field.title}<span class="text-muted-foreground">{field.title}</span>{/if}
		<input type="checkbox" id={field.id} {checked} onchange={change} aria-invalid={!!field.error} />
		{field.label}
	</label>
	{#if field.info}<p class="text-muted-foreground text-xs">{field.info}</p>{/if}
	{#if field.error}<p class="text-xs text-red-600">{field.error}</p>{/if}
{/if}
