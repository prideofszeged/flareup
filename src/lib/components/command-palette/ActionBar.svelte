<script lang="ts">
	/* eslint-disable svelte/no-unused-props -- All handlers are used via barActions.* */
	import type { UnifiedItem } from '$lib/command-palette.svelte';
	import ActionBar from '$lib/components/nodes/shared/ActionBar.svelte';
	import type { ActionDefinition } from '../nodes/shared/actions';

	type Props = {
		selectedItem: UnifiedItem | undefined;
		actions: {
			handleEnter: () => Promise<void>;
			handleResetRanking: () => Promise<void>;
			handleCopyDeeplink: () => void;
			handleConfigureCommand: () => void;
			handleEditAutomation: () => void;
			handleViewAutomationRuns: () => void;
			handleToggleAutomationEnabled: () => Promise<void>;
			handleDuplicateAutomation: () => Promise<void>;
			handleCopyAppName: () => void;
			handleCopyAppPath: () => void;
			handleHideApp: () => Promise<void>;
			handleSetAlias: (alias: string) => Promise<void>;
		};
		setSearchText: (text: string) => void;
	};

	let { selectedItem, actions: barActions, setSearchText }: Props = $props();

	async function handleAddAlias() {
		const alias = prompt('Enter alias for this command:');
		if (alias) {
			console.log('[ActionBar] Setting alias:', alias, 'for item:', selectedItem);
			try {
				await barActions.handleSetAlias(alias);
				console.log('[ActionBar] Alias set successfully');
			} catch (error) {
				console.error('[ActionBar] Failed to set alias:', error);
			}
		}
	}

	const actions: ActionDefinition[] = $derived.by(() => {
		if (!selectedItem) return [];

		if (selectedItem.type === 'calculator') {
			return [
				{
					title: 'Copy Answer',
					handler: barActions.handleEnter
				},
				{
					title: 'Put Answer in Search Bar',
					shortcut: { key: 'enter', modifiers: ['ctrl', 'shift'] },
					handler: () => setSearchText(selectedItem.data.result)
				}
			];
		}

		if (selectedItem.type === 'plugin') {
			const isAutomation =
				typeof selectedItem.data?.pluginPath === 'string' &&
				selectedItem.data.pluginPath.startsWith('automation:run:');
			if (isAutomation) {
				const enabled = Boolean(selectedItem.data?.enabled);
				return [
					{
						title: 'Run Automation',
						handler: barActions.handleEnter
					},
					{
						title: 'Edit Automation',
						handler: barActions.handleEditAutomation
					},
					{
						title: 'View Run History',
						handler: barActions.handleViewAutomationRuns
					},
					{
						title: 'Duplicate Automation',
						handler: barActions.handleDuplicateAutomation
					},
					{
						title: enabled ? 'Disable Automation' : 'Enable Automation',
						handler: barActions.handleToggleAutomationEnabled
					},
					{
						title: selectedItem.alias ? `Change Alias (${selectedItem.alias})` : 'Assign Alias',
						handler: handleAddAlias
					}
				];
			}

			return [
				{
					title: 'Open Command',
					handler: barActions.handleEnter
				},
				{
					title: 'Reset Ranking',
					handler: barActions.handleResetRanking
				},
				{
					title: 'Copy Deeplink',
					shortcut: { key: 'c', modifiers: ['ctrl', 'shift'] },
					handler: barActions.handleCopyDeeplink
				},
				{
					title: 'Configure Command',
					shortcut: { key: ',', modifiers: ['ctrl', 'shift'] },
					handler: barActions.handleConfigureCommand
				},
				{
					title: selectedItem.alias ? `Change Alias (${selectedItem.alias})` : 'Assign Alias',
					handler: handleAddAlias
				}
			];
		}

		if (selectedItem.type === 'app') {
			return [
				{
					title: 'Open Application',
					handler: barActions.handleEnter
				},
				{
					title: 'Reset Ranking',
					handler: barActions.handleResetRanking
				},
				{
					title: 'Copy Name',
					shortcut: { key: '.', modifiers: ['ctrl'] },
					handler: barActions.handleCopyAppName
				},
				{
					title: 'Copy Path',
					shortcut: { key: '.', modifiers: ['ctrl', 'shift'] },
					handler: barActions.handleCopyAppPath
				},
				{
					title: 'Hide Application',
					shortcut: { key: 'h', modifiers: ['ctrl'] },
					handler: barActions.handleHideApp
				},
				{
					title: selectedItem.alias ? `Change Alias (${selectedItem.alias})` : 'Assign Alias',
					handler: handleAddAlias
				}
			];
		}

		if (selectedItem.type === 'quicklink') {
			return [
				{
					title: 'Open Quicklink',
					handler: barActions.handleEnter
				},
				{
					title: selectedItem.alias ? `Change Alias (${selectedItem.alias})` : 'Assign Alias',
					handler: handleAddAlias
				}
			];
		}

		return [];
	});
</script>

{#if selectedItem}
	<ActionBar {actions} alias={selectedItem.alias} />
{/if}
