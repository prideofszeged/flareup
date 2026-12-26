<script lang="ts">
	import type { PluginInfo } from '@flare/protocol';
	import { APP_VERSION } from '$lib/version';
	import Calculator from '$lib/components/Calculator.svelte';
	import BaseList from '$lib/components/BaseList.svelte';
	import ListItemBase from '../nodes/shared/ListItemBase.svelte';
	import path from 'path';
	import { tick, onMount } from 'svelte';
	import type { Quicklink } from '$lib/quicklinks.svelte';
	import { appsStore } from '$lib/apps.svelte';
	import { frecencyStore } from '$lib/frecency.svelte';
	import { quicklinksStore } from '$lib/quicklinks.svelte';
	import {
		useCommandPaletteItems,
		useCommandPaletteActions,
		type AiCommand
	} from '$lib/command-palette.svelte';
	import CommandPaletteActionBar from './ActionBar.svelte';
	import { focusManager } from '$lib/focus.svelte';
	import HeaderInput from '../HeaderInput.svelte';
	import { Input } from '$lib/components/ui/input';
	import MainLayout from '../layout/MainLayout.svelte';
	import Header from '../layout/Header.svelte';
	import { settingsStore } from '$lib/settings.svelte';
	import { viewManager } from '$lib/viewManager.svelte';
	import Icon from '../Icon.svelte';
	import { invoke } from '@tauri-apps/api/core';

	type Props = {
		plugins: PluginInfo[];
		onRunPlugin: (plugin: PluginInfo) => void;
	};

	let { plugins, onRunPlugin }: Props = $props();

	const { apps: installedApps } = $derived(appsStore);
	const duplicateNames = $derived.by(() => {
		const names = new Set<string>();
		const duplicates = new Set<string>();
		for (const app of installedApps) {
			if (names.has(app.name)) duplicates.add(app.name);
			names.add(app.name);
		}
		return duplicates;
	});
	const { quicklinks } = $derived(quicklinksStore);
	const { data: frecencyData } = $derived(frecencyStore);

	let searchText = $state('');
	let quicklinkArgument = $state('');
	let selectedIndex = $state(0);
	let listElement: HTMLElement | null = $state(null);
	let searchInputEl: HTMLInputElement | null = $state(null);
	let argumentInputEl: HTMLInputElement | null = $state(null);
	let selectedQuicklinkForArgument: Quicklink | null = $state(null);

	const { displayItems } = $derived.by(
		useCommandPaletteItems({
			searchText: () => searchText,
			plugins: () => plugins,
			installedApps: () => installedApps,
			quicklinks: () => quicklinks,
			frecencyData: () => frecencyData,
			selectedQuicklinkForArgument: () => selectedQuicklinkForArgument
		})
	);

	const selectedItem = $derived(displayItems[selectedIndex]);

	// Focus input on mount and when window gains focus
	onMount(() => {
		// Focus immediately on mount
		searchInputEl?.focus();

		// Also focus when window gains focus (for hotkey activation)
		const handleWindowFocus = () => {
			if (focusManager.activeScope === 'main-input') {
				searchInputEl?.focus();
			}
		};

		window.addEventListener('focus', handleWindowFocus);

		// Also handle visibility changes
		const handleVisibility = () => {
			if (!document.hidden && focusManager.activeScope === 'main-input') {
				tick().then(() => searchInputEl?.focus());
			}
		};
		document.addEventListener('visibilitychange', handleVisibility);

		return () => {
			window.removeEventListener('focus', handleWindowFocus);
			document.removeEventListener('visibilitychange', handleVisibility);
		};
	});

	$effect(() => {
		if (focusManager.activeScope === 'main-input') {
			tick().then(() => {
				searchInputEl?.focus();
			});
		}
	});

	$effect(() => {
		if (focusManager.activeScope === 'quicklink-argument') {
			tick().then(() => {
				argumentInputEl?.focus();
			});
		}
	});

	function resetState() {
		searchText = '';
		quicklinkArgument = '';
		selectedIndex = 0;
		selectedQuicklinkForArgument = null;
	}

	function focusArgumentInput() {
		focusManager.requestFocus('quicklink-argument');
	}

	async function setSearchText(text: string) {
		searchText = text;
	}

	const actions = useCommandPaletteActions({
		selectedItem: () => selectedItem,
		onRunPlugin,
		onExecuteAiCommand: handleExecuteAiCommand,
		resetState,
		focusArgumentInput
	});

	$effect(() => {
		const item = displayItems[selectedIndex];
		if (item?.type === 'quicklink' && item.data.link.includes('{argument}')) {
			selectedQuicklinkForArgument = item.data;
		} else {
			selectedQuicklinkForArgument = null;
		}
	});

	$effect(() => {
		if (!selectedQuicklinkForArgument) {
			focusManager.releaseFocus('quicklink-argument');
		}
	});

	async function handleArgumentKeydown(e: KeyboardEvent) {
		if (e.key === 'Enter') {
			e.preventDefault();
			if (selectedQuicklinkForArgument) {
				await actions.executeQuicklink(selectedQuicklinkForArgument, quicklinkArgument);
			}
		} else if (e.key === 'Escape' || (e.key === 'Backspace' && quicklinkArgument === '')) {
			e.preventDefault();
			focusManager.releaseFocus('quicklink-argument');
		}
	}

	async function toggleCloseOnBlur() {
		settingsStore.settings.closeOnBlur = !settingsStore.settings.closeOnBlur;
		await settingsStore.saveSettings();
	}

	const closeOnBlurEnabled = $derived(settingsStore.settings.closeOnBlur);

	// Execute an AI command by triggering Quick AI with substituted prompt
	async function handleExecuteAiCommand(command: AiCommand) {
		try {
			// Get selection and clipboard for placeholder substitution
			const selection = await invoke<string>('get_selected_text').catch(() => '');
			const clipboard = await invoke<{ text?: string }>('clipboard_read').catch(() => null);

			const substitutedPrompt = await invoke<string>('substitute_placeholders', {
				promptTemplate: command.promptTemplate,
				selection: selection || null,
				clipboard: clipboard?.text || null,
				input: searchText || null,
				browserText: null
			});

			// Store the prompt in viewManager and show Quick AI
			viewManager.quickAiPrompt = substitutedPrompt;
			viewManager.quickAiSelection = selection || '';
			viewManager.showQuickAi(substitutedPrompt, selection || '');
			resetState();
		} catch (error) {
			console.error('Failed to execute AI command:', error);
		}
	}

	$effect(() => {
		// Keep errors with their original search, even when a refresh removes
		// the previous selection.
		void searchText;
		actions.clearFailure();
	});

	// Tab key triggers Quick AI when there's text in the search input AND input is focused
	function handleSearchKeydown(e: KeyboardEvent) {
		if (e.key === 'Enter' && (e.repeat || actions.busy)) {
			e.preventDefault();
			e.stopPropagation();
			return;
		}
		if (actions.failure?.app && e.ctrlKey && e.key.toLowerCase() === 'r') {
			e.preventDefault();
			e.stopPropagation();
			void actions.retryLaunch();
			return;
		}
		// Only intercept Tab if search input is focused and has text
		if (e.key === 'Tab' && searchText.trim() && document.activeElement === searchInputEl) {
			console.log('[CommandPalette] Tab detected with focused input and text, triggering Quick AI');
			e.preventDefault();
			e.stopPropagation();
			// Fire off the async operation without awaiting
			(async () => {
				// Get selected text from the system if available
				let selection = '';
				try {
					selection = await invoke<string>('get_selected_text');
				} catch {
					// Silently ignore - no selection available
				}
				viewManager.showQuickAi(searchText.trim(), selection);
			})();
		}
	}
</script>

<svelte:window on:keydown|capture={handleSearchKeydown} />

<MainLayout>
	{#snippet header()}
		<Header>
			<div class="relative flex w-full items-center">
				<HeaderInput
					placeholder={selectedQuicklinkForArgument
						? selectedQuicklinkForArgument.name
						: 'Search for apps and commands...'}
					bind:value={searchText}
					bind:ref={searchInputEl}
					autofocus
					class="!pl-0"
				/>

				{#if selectedQuicklinkForArgument}
					<div
						class="pointer-events-none absolute top-0 left-0 flex h-full w-full items-center pl-4"
					>
						<span class="text-lg whitespace-pre text-transparent"
							>{searchText || selectedQuicklinkForArgument.name}</span
						>
						<span class="w-2"></span>
						<div class="pointer-events-auto">
							<div class="inline-grid items-center">
								<span
									class="invisible col-start-1 row-start-1 px-3 text-base whitespace-pre md:text-sm"
									aria-hidden="true"
								>
									{quicklinkArgument || 'Query'}
								</span>

								<Input
									class="border-border col-start-1 row-start-1 h-7 w-full"
									placeholder="Query"
									bind:value={quicklinkArgument}
									bind:ref={argumentInputEl}
									onkeydown={handleArgumentKeydown}
								/>
							</div>
						</div>
					</div>
				{/if}
			</div>

			<!-- Pin/Unpin toggle for close-on-blur -->
			<button
				onclick={toggleCloseOnBlur}
				tabindex={-1}
				class="hover:bg-accent ml-2 flex shrink-0 items-center rounded p-1.5 transition-colors"
				title={closeOnBlurEnabled
					? 'Pin window (disable close on blur)'
					: 'Unpin window (enable close on blur)'}
			>
				<Icon
					icon={closeOnBlurEnabled ? 'pin-16' : 'pin-disabled-16'}
					class="size-4 {closeOnBlurEnabled ? 'text-muted-foreground' : 'text-primary'}"
				/>
			</button>
		</Header>
	{/snippet}

	{#snippet content()}
		{#if actions.failure}
			<div
				role="alert"
				class="border-destructive/40 bg-destructive/10 flex items-center gap-3 border-b px-4 py-2 text-sm"
			>
				<span class="min-w-0 grow break-words">{actions.failure.message}</span>
				{#if actions.failure.app}
					<button
						type="button"
						class="bg-background hover:bg-accent shrink-0 rounded border px-2 py-1"
						onclick={actions.retryLaunch}
						onkeydown={(e) => {
							if (e.key === 'Enter') e.stopPropagation();
						}}
					>
						Refresh and retry <kbd class="text-muted-foreground ml-1 text-xs">Ctrl+R</kbd>
					</button>
				{/if}
			</div>
		{/if}
		<div
			class="grow overflow-y-auto"
			data-testid="command-palette-content"
			aria-busy={actions.busy}
		>
			<BaseList
				items={displayItems.map((item) => ({ ...item, itemType: 'item' }))}
				onenter={actions.activateItem}
				bind:selectedIndex
				bind:listElement
			>
				{#snippet itemSnippet({ item, isSelected, onclick })}
					{#if item.type === 'calculator'}
						<Calculator
							searchText={item.data.value}
							mathResult={item.data.result}
							mathResultType={item.data.resultType}
							{isSelected}
							onSelect={onclick}
						/>
					{:else if item.type === 'plugin'}
						{@const assetsPath = path.dirname(item.data.pluginPath) + '/assets'}
						<ListItemBase
							title={item.data.title}
							subtitle={item.data.pluginTitle}
							icon={item.data.icon || 'app-window-16'}
							{assetsPath}
							{isSelected}
							{onclick}
						>
							{#snippet accessories()}
								{#if item.alias}
									<span
										class="mr-2 rounded border border-emerald-500/50 bg-emerald-500/20 px-1.5 py-0.5 text-xs font-medium text-emerald-400"
									>
										{item.alias}
									</span>
								{/if}
								<span class="text-muted-foreground ml-auto text-xs whitespace-nowrap">
									Command
								</span>
							{/snippet}
						</ListItemBase>
					{:else if item.type === 'app'}
						<ListItemBase
							title={item.data.name}
							subtitle={duplicateNames.has(item.data.name)
								? item.data.id.slice('desktop:'.length)
								: item.data.comment}
							icon={item.data.icon_path ?? 'app-window-16'}
							{isSelected}
							{onclick}
						>
							{#snippet accessories()}
								{#if item.alias}
									<span
										class="mr-2 rounded border border-emerald-500/50 bg-emerald-500/20 px-1.5 py-0.5 text-xs font-medium text-emerald-400"
									>
										{item.alias}
									</span>
								{/if}
								<span class="text-muted-foreground ml-auto text-xs whitespace-nowrap">
									{item.data.source === 'System' ? 'Application' : item.data.source}
								</span>
							{/snippet}
						</ListItemBase>
					{:else if item.type === 'quicklink'}
						<ListItemBase
							title={item.data.name}
							subtitle={item.data.link.replace(/\{argument\}/g, '...')}
							icon={item.data.icon ?? 'link-16'}
							{isSelected}
							{onclick}
						>
							{#snippet accessories()}
								{#if item.alias}
									<span
										class="mr-2 rounded border border-emerald-500/50 bg-emerald-500/20 px-1.5 py-0.5 text-xs font-medium text-emerald-400"
									>
										{item.alias}
									</span>
								{/if}
								<span class="text-muted-foreground ml-auto text-xs whitespace-nowrap">
									Quicklink
								</span>
							{/snippet}
						</ListItemBase>
					{:else if item.type === 'ai-command'}
						<ListItemBase
							title={item.data.name}
							subtitle={item.data.promptTemplate.substring(0, 60) +
								(item.data.promptTemplate.length > 60 ? '...' : '')}
							icon="stars-16"
							{isSelected}
							{onclick}
						>
							{#snippet accessories()}
								{#if item.alias}
									<span
										class="mr-2 rounded border border-emerald-500/50 bg-emerald-500/20 px-1.5 py-0.5 text-xs font-medium text-emerald-400"
									>
										{item.alias}
									</span>
								{/if}
								<span class="text-muted-foreground ml-auto text-xs whitespace-nowrap">
									AI Command
								</span>
							{/snippet}
						</ListItemBase>
					{/if}
				{/snippet}
			</BaseList>
		</div>
	{/snippet}

	{#snippet footer()}
		<CommandPaletteActionBar {selectedItem} {actions} {setSearchText} />
		<div class="text-muted-foreground/50 absolute right-0 bottom-2 left-0 text-center text-[10px]">
			v{APP_VERSION}
		</div>
	{/snippet}
</MainLayout>
