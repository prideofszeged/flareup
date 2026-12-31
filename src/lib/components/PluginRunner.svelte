<script lang="ts">
	import { setContext } from 'svelte';
	import MainLayout from '$lib/components/layout/MainLayout.svelte';
	import Header from '$lib/components/layout/Header.svelte';
	import Content from '$lib/components/layout/Content.svelte';
	import { uiStore } from '$lib/ui.svelte';
	import path from 'path';
	import ActionBar from './nodes/shared/ActionBar.svelte';
	import NodeRenderer from './NodeRenderer.svelte';
	import { SvelteMap } from 'svelte/reactivity';
	import { sidecarService } from '$lib/sidecar.svelte';
	import HeaderInput from './HeaderInput.svelte';
	import { nodeToActionDefinition } from './nodes/shared/actions';

	const { uiTree, rootNodeId, selectedNodeId, toasts, currentRunningPlugin, allActions } =
		$derived(uiStore);

	type Props = {
		onPopView: () => void;
		onToastAction: (toastId: number, actionType: 'primary' | 'secondary') => void;
	};

	let { onPopView, onToastAction }: Props = $props();

	const rootNode = $derived(uiTree.get(rootNodeId!));
	// Keep the same input from launch through the first sidecar batch.
	const searchable = $derived(!rootNode || rootNode.type === 'List' || rootNode.type === 'Grid');
	const selectedItemNode = $derived(uiTree.get(selectedNodeId!));
	let searchText = $state('');
	let firstView = true;
	const icon = $derived(currentRunningPlugin?.icon);
	const navigationTitle = $derived(
		(rootNode?.props.navigationTitle as string | undefined) ?? currentRunningPlugin?.title
	);
	const toastToShow = $derived(Array.from(toasts.entries()).sort((a, b) => b[0] - a[0])[0]?.[1]);
	const formValues = new SvelteMap<string, unknown>();

	const assetsPath = $derived(
		currentRunningPlugin ? path.dirname(currentRunningPlugin.pluginPath) + '/assets' : ''
	);
	setContext('assetsPath', () => assetsPath);
	setContext('form-context', {
		register: (fieldId: string, value: unknown) => {
			formValues.set(fieldId, value);
		}
	});

	function handleSelect(nodeId: number | undefined) {
		uiStore.selectedNodeId = nodeId;
	}

	function handleDispatch(instanceId: number, handlerName: string, args: unknown[]) {
		const instance = uiTree.get(instanceId);
		if (instance?.type === 'Action.SubmitForm' && handlerName === 'onSubmit') {
			const valuesObject = Object.fromEntries(formValues.entries());
			sidecarService.dispatchEvent('dispatch-event', {
				instanceId,
				handlerName,
				args: [valuesObject]
			});
			formValues.clear();
		} else {
			sidecarService.dispatchEvent('dispatch-event', { instanceId, handlerName, args });
		}
	}

	$effect(() => {
		if (!rootNode) return;
		// Discard type-ahead if the extension opened a form or detail. Keep a
		// real list query when navigating into a detail and back.
		if (firstView && !searchable) searchText = '';
		firstView = false;
		if (searchable) handleDispatch(rootNode.id, 'onSearchTextChange', [searchText]);
	});
</script>

{#if currentRunningPlugin || rootNode}
	<MainLayout>
		{#snippet header()}
			<Header
				showBackButton={true}
				isLoading={(rootNode?.props.isLoading as boolean) ?? false}
				{onPopView}
			>
				{#if searchable}
					<HeaderInput
						recoverOnBlur
						placeholder={(rootNode?.props.searchBarPlaceholder as string) ?? 'Search...'}
						bind:value={searchText}
						autofocus
						class="!pl-2.5"
					/>
				{:else if rootNode?.type === 'Form'}
					<div class="grow"></div>
				{/if}
				{#snippet actions()}
					{@const searchBarAccessoryId = rootNode?.namedChildren?.searchBarAccessory}
					{#if rootNode && searchBarAccessoryId && (rootNode.type === 'List' || rootNode.type === 'Grid' || rootNode.type === 'Form')}
						{#key searchBarAccessoryId}
							<NodeRenderer nodeId={searchBarAccessoryId} {uiTree} onDispatch={handleDispatch} />
						{/key}
					{/if}
				{/snippet}
			</Header>
		{/snippet}

		{#snippet content()}
			{#if !rootNode}
				<div class="text-muted-foreground grid grow place-items-center" role="status">
					Opening {navigationTitle ?? 'extension'}…
				</div>
			{:else}
				<Content
					{rootNode}
					{selectedItemNode}
					{uiTree}
					onDispatch={handleDispatch}
					onSelect={handleSelect}
					{searchText}
				/>
			{/if}
		{/snippet}

		{#snippet footer()}
			<ActionBar
				actions={rootNode
					? allActions.map((node) => nodeToActionDefinition(node, handleDispatch))
					: []}
				{icon}
				title={navigationTitle}
				toast={toastToShow}
				{onToastAction}
			/>
		{/snippet}
	</MainLayout>
{/if}
