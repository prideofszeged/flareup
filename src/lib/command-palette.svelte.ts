import type { PluginInfo } from '@flare/protocol';
import { invoke } from '@tauri-apps/api/core';
import { getCurrentWindow } from '@tauri-apps/api/window';
import Fuse from 'fuse.js';
import { writeText } from '@tauri-apps/plugin-clipboard-manager';
import type { Quicklink } from '$lib/quicklinks.svelte';
import { frecencyStore } from './frecency.svelte';
import { viewManager } from './viewManager.svelte';
import { appsStore, type App } from './apps.svelte';
import { aliasesStore } from './aliases.svelte';

export type UnifiedItem = {
	type: 'calculator' | 'plugin' | 'app' | 'quicklink' | 'ai-command';
	id: string;
	// eslint-disable-next-line @typescript-eslint/no-explicit-any -- Union type with discriminated access
	data: any;
	score: number;
	alias?: string;
};

export type AiCommand = {
	id: string;
	name: string;
	icon: string | null;
	promptTemplate: string;
	model: string | null;
	creativity: string | null;
	outputAction: string;
	hotkey: string | null;
	createdAt: number;
	updatedAt: number;
};

type UseCommandPaletteItemsArgs = {
	searchText: () => string;
	plugins: () => PluginInfo[];
	installedApps: () => App[];
	quicklinks: () => Quicklink[];
	frecencyData: () => { itemId: string; useCount: number; lastUsedAt: number }[];
	selectedQuicklinkForArgument: () => Quicklink | null;
};

let cachedAiCommands = $state<AiCommand[]>([]);
let aiCommandsLoaded = $state(false);
let aiCommandsRefreshKey = $state(0);

async function loadAiCommands(): Promise<AiCommand[]> {
	if (aiCommandsLoaded) return cachedAiCommands;
	try {
		const commands = await invoke<AiCommand[]>('list_ai_commands');
		cachedAiCommands = commands ?? [];
		aiCommandsLoaded = true;
	} catch (error) {
		console.error('Failed to load AI commands:', error);
		cachedAiCommands = [];
	}
	return cachedAiCommands;
}

// Refresh AI commands cache
export function refreshAiCommandsCache() {
	aiCommandsLoaded = false;
	cachedAiCommands = [];
	aiCommandsRefreshKey += 1;
}

export function useCommandPaletteItems({
	searchText,
	plugins,
	installedApps,
	quicklinks,
	frecencyData,
	selectedQuicklinkForArgument
}: UseCommandPaletteItemsArgs) {
	const allSearchableItems = $derived.by(() => {
		// eslint-disable-next-line @typescript-eslint/no-explicit-any -- Union type with discriminated access
		const items: { type: 'plugin' | 'app' | 'quicklink' | 'ai-command'; id: string; data: any }[] =
			[];
		items.push(...plugins().map((p) => ({ type: 'plugin', id: p.pluginPath, data: p }) as const));
		items.push(...installedApps().map((a) => ({ type: 'app', id: a.id, data: a }) as const));
		items.push(
			...quicklinks().map((q) => ({ type: 'quicklink', id: `quicklink-${q.id}`, data: q }) as const)
		);
		// Add AI commands from cache
		items.push(
			...cachedAiCommands.map(
				(c) => ({ type: 'ai-command', id: `ai-command-${c.id}`, data: c }) as const
			)
		);
		return items;
	});

	// Load AI commands on first render
	$effect(() => {
		void aiCommandsRefreshKey;
		void loadAiCommands();
	});

	const fuse = $derived(
		new Fuse(allSearchableItems, {
			keys: [
				'data.title',
				'data.pluginTitle',
				'data.description',
				'data.name',
				'data.comment',
				'data.link',
				'data.promptTemplate'
			],
			threshold: 0.4,
			includeScore: true
		})
	);

	let calculatorResult = $state<{ value: string; type: string } | null>(null);
	let calculationId = 0;

	$effect(() => {
		const term = searchText();
		calculationId++;
		const currentCalculationId = calculationId;

		if (!term.trim() || selectedQuicklinkForArgument()) {
			calculatorResult = null;
			return;
		}

		(async () => {
			try {
				const resultJson = await invoke<string>('calculate_soulver', { expression: term.trim() });

				if (currentCalculationId !== calculationId) {
					return; // Stale request
				}

				const result = JSON.parse(resultJson) as {
					value: string;
					type: string;
					error?: string;
				};

				if (result.error) {
					console.error('Soulver error:', result.error);
					calculatorResult = null;
					return;
				}

				if (result.type === 'none' || !result.value) {
					calculatorResult = null;
					return;
				}

				if (result.value === term.trim()) {
					calculatorResult = null;
					return;
				}

				calculatorResult = { value: result.value, type: result.type };
			} catch (e) {
				if (currentCalculationId !== calculationId) {
					return; // Stale request
				}
				console.error('Soulver invocation failed:', e);
				calculatorResult = null;
			}
		})();
	});

	const displayItems = $derived.by(() => {
		let items: (UnifiedItem & { fuseScore?: number; alias?: string })[] = [];
		const term = searchText();
		const termLower = term.trim().toLowerCase();
		const aliases =
			aliasesStore.aliases && typeof aliasesStore.aliases === 'object' ? aliasesStore.aliases : {};

		// Build reverse lookup: command_id -> alias
		const commandToAlias = new Map<string, string>();
		for (const [alias, commandId] of Object.entries(aliases)) {
			commandToAlias.set(appsStore.resolveId(commandId), alias);
		}

		if (term.trim()) {
			items = fuse.search(term).map((result) => ({
				...result.item,
				score: 0,
				fuseScore: result.score,
				alias: commandToAlias.get(result.item.id)
			}));

			// Do not turn fuzzy aliases into a manual action. A title can still be
			// selected deliberately, but an alias contributes only on an exact match.
			for (const item of allSearchableItems) {
				if (
					item.type === 'plugin' &&
					item.data?.triggerAlias?.toLowerCase() === termLower &&
					!items.some((result) => result.id === item.id)
				) {
					items.push({ ...item, score: 20000 });
				}
			}

			// Check if search term matches an alias exactly or partially
			const aliasMatch = Object.entries(aliases).find(
				([alias]) => alias.toLowerCase() === termLower || alias.toLowerCase().startsWith(termLower)
			);

			if (aliasMatch) {
				const [matchedAlias, storedId] = aliasMatch;
				const commandId = appsStore.resolveId(storedId);
				const matchedItem = allSearchableItems.find((item) => item.id === commandId);
				if (matchedItem) {
					// Remove if already in results (to avoid duplicates)
					items = items.filter((item) => item.id !== commandId);
					// Add at the beginning with high score
					items.unshift({
						...matchedItem,
						score: 10000, // Very high score to appear first
						fuseScore: 0,
						alias: matchedAlias
					});
				}
			}
		} else {
			// No search term - show all items with their aliases
			items = allSearchableItems.map((item) => ({
				...item,
				score: 0,
				fuseScore: 1,
				alias: commandToAlias.get(item.id)
			}));
		}

		const frecencyMap = new Map<string, { useCount: number; lastUsedAt: number }>();
		for (const data of frecencyData()) {
			const id = appsStore.resolveId(data.itemId);
			const previous = frecencyMap.get(id);
			frecencyMap.set(id, {
				useCount: (previous?.useCount ?? 0) + data.useCount,
				lastUsedAt: Math.max(previous?.lastUsedAt ?? 0, data.lastUsedAt)
			});
		}
		const gravity = 1.8;

		items.forEach((item) => {
			const frecency = frecencyMap.get(item.id);
			let frecencyScore = 0;
			if (frecency) {
				// Backend stores timestamp in nanoseconds, convert to seconds
				const lastUsedSeconds = frecency.lastUsedAt / 1_000_000_000;
				const nowSeconds = Date.now() / 1000;
				const ageInHours = Math.max(1, (nowSeconds - lastUsedSeconds) / 3600);
				frecencyScore = (frecency.useCount * 1000) / Math.pow(ageInHours + 2, gravity);
			}
			const textScore = item.fuseScore !== undefined ? 1 - item.fuseScore * 100 : 0;
			const typedAlias = (
				typeof item.data?.triggerAlias === 'string' ? item.data.triggerAlias.trim() : ''
			).toLowerCase();
			let typedTriggerScore = 0;
			if (typedAlias && termLower) {
				if (typedAlias === termLower) {
					typedTriggerScore = 20000;
				}
			}
			item.score = Math.max(item.score, frecencyScore + textScore, typedTriggerScore);
		});

		items.sort((a, b) => b.score - a.score);

		const calcRes = calculatorResult;
		if (calcRes) {
			items.unshift({
				type: 'calculator',
				id: 'calculator',
				data: {
					value: term,
					result: calcRes.value,
					resultType: calcRes.type
				},
				score: 9999
			});
		}

		// Deduplicate by ID, but prefer items that have an alias attached
		const seenIds = new Map<string, (typeof items)[0]>();
		for (const item of items) {
			const existing = seenIds.get(item.id);
			if (!existing) {
				seenIds.set(item.id, item);
			} else if (item.alias && !existing.alias) {
				// Prefer the item with alias
				seenIds.set(item.id, item);
			}
			// Otherwise keep the existing (first seen)
		}

		return [...seenIds.values()];
	});

	return () => ({
		displayItems
	});
}

type UseCommandPaletteActionsArgs = {
	selectedItem: () => UnifiedItem | undefined;
	searchText: () => string;
	onRunPlugin: (plugin: PluginInfo, activation?: { typedAliasQuery: string }) => void;
	onAutomationChanged?: () => void | Promise<void>;
	onExecuteAiCommand: (command: AiCommand) => void;
	resetState: () => void;
	focusArgumentInput: () => void;
};

export function useCommandPaletteActions({
	selectedItem,
	searchText,
	onRunPlugin,
	onAutomationChanged,
	onExecuteAiCommand,
	resetState,
	focusArgumentInput
}: UseCommandPaletteActionsArgs) {
	let busy = $state(false);
	let failure = $state<{ id: string; message: string; app?: App } | null>(null);

	function clearFailure() {
		failure = null;
	}

	async function launch(app: App, refresh = false) {
		if (busy) return;
		busy = true;
		clearFailure();
		try {
			if (refresh) {
				await appsStore.fetchApps(true);
				const current = appsStore.apps.find((candidate) => candidate.id === app.id);
				if (!current)
					throw new Error('No longer installed or visible. Choose another application.');
				app = current;
			}
			await invoke('launch_app', { id: app.id });
		} catch (error) {
			failure = {
				id: app.id,
				app,
				message: `${app.name} (${app.source}) — ${error instanceof Error ? error.message : String(error)}`
			};
			busy = false;
			return;
		}
		// Dispatch has already succeeded. A ranking or hide error must never offer
		// to launch the same app again.
		try {
			await frecencyStore.recordUsage(app.id);
			await getCurrentWindow().hide();
		} catch (error) {
			console.error('Could not finish application launch:', error);
		} finally {
			busy = false;
		}
	}

	async function retryLaunch() {
		if (failure?.app) await launch(failure.app, true);
	}

	async function executeQuicklink(quicklink: Quicklink, argument?: string) {
		const finalLink = argument
			? quicklink.link.replace(/\{argument\}/g, encodeURIComponent(argument))
			: quicklink.link.replace(/\{argument\}/g, '');
		if (busy) return;
		busy = true;
		clearFailure();
		const id = `quicklink-${quicklink.id}`;
		try {
			await invoke('execute_quicklink', {
				link: finalLink,
				application: quicklink.application
			});
			await frecencyStore.recordUsage(id);
			resetState();
		} catch (error) {
			failure = { id, message: `${quicklink.name} — ${String(error)}` };
		} finally {
			busy = false;
		}
	}

	async function handleEnter(clicked?: UnifiedItem) {
		const item = clicked ?? selectedItem();
		if (!item || busy) return;
		clearFailure();
		if (item.type !== 'app' && item.type !== 'quicklink') await frecencyStore.recordUsage(item.id);

		switch (item.type) {
			case 'calculator': {
				writeText(item.data.result);
				break;
			}
			case 'plugin': {
				const plugin = item.data as PluginInfo & { triggerAlias?: string };
				const typedAlias = plugin.triggerAlias?.trim();
				const explicitTypedAlias = Boolean(
					typedAlias && typedAlias.toLowerCase() === searchText().trim().toLowerCase()
				);
				if (explicitTypedAlias) {
					onRunPlugin(plugin, { typedAliasQuery: searchText().trim() });
				} else {
					onRunPlugin(plugin);
				}
				break;
			}
			case 'app': {
				await launch(item.data as App);
				break;
			}
			case 'quicklink': {
				const quicklink = item.data as Quicklink;
				if (quicklink.link.includes('{argument}')) {
					focusArgumentInput();
				} else {
					await executeQuicklink(quicklink);
				}
				break;
			}
			case 'ai-command': {
				onExecuteAiCommand(item.data as AiCommand);
				break;
			}
		}
	}

	async function handleResetRanking() {
		const item = selectedItem();
		if (item) {
			if (item.type === 'app' && appsStore.legacyIds.get(item.data.exec) === item.id) {
				await frecencyStore.deleteEntry(item.data.exec);
			}
			await frecencyStore.deleteEntry(item.id);
		}
	}

	function handleCopyDeeplink() {
		const item = selectedItem();
		if (item?.type !== 'plugin') return;
		const plugin = item.data as PluginInfo;
		const authorOrOwner =
			plugin.owner === 'raycast'
				? 'raycast'
				: typeof plugin.author === 'string'
					? plugin.author
					: (plugin.author?.name ?? 'unknown');

		const deeplink = `raycast://extensions/${authorOrOwner}/${plugin.pluginName}/${plugin.commandName}`;
		writeText(deeplink);
	}

	function handleConfigureCommand() {
		const item = selectedItem();
		if (item?.type !== 'plugin') return;
		viewManager.showSettings(item.data.pluginName);
	}

	function getAutomationIdFromSelected(): string | null {
		const item = selectedItem();
		if (item?.type !== 'plugin') return null;
		const plugin = item.data as PluginInfo;
		const prefix = 'automation:run:';
		if (!plugin.pluginPath.startsWith(prefix)) return null;
		return plugin.pluginPath.slice(prefix.length);
	}

	function handleEditAutomation() {
		const automationId = getAutomationIdFromSelected();
		if (!automationId) return;
		viewManager.showAutomationDetail(automationId);
	}

	async function handleToggleAutomationEnabled() {
		const item = selectedItem();
		const automationId = getAutomationIdFromSelected();
		if (!item || !automationId) return;
		const enabled = Boolean(item.data?.enabled);
		await invoke('automation_set_enabled', { id: automationId, enabled: !enabled });
		await onAutomationChanged?.();
		await invoke('show_hud', {
			title: `${!enabled ? 'Enabled' : 'Disabled'} automation`
		});
	}

	async function handleDuplicateAutomation() {
		const automationId = getAutomationIdFromSelected();
		if (!automationId) return;
		await invoke('automation_duplicate', { id: automationId });
		await invoke('show_hud', { title: 'Automation duplicated' });
	}

	function handleViewAutomationRuns() {
		const automationId = getAutomationIdFromSelected();
		if (!automationId) return;
		viewManager.showAutomationDetail(automationId);
	}

	function handleCopyAppName() {
		const item = selectedItem();
		if (item?.type !== 'app') return;
		writeText(item.data.name);
	}

	function handleCopyAppPath() {
		const item = selectedItem();
		if (item?.type !== 'app') return;
		writeText(item.data.exec);
	}

	async function handleHideApp() {
		const item = selectedItem();
		if (item?.type !== 'app') return;
		await frecencyStore.hideItem(item.id);
	}

	async function handleSetAlias(alias: string) {
		const item = selectedItem();
		if (!item) return;
		await aliasesStore.setAlias(alias, item.id);
	}

	return {
		get failure() {
			return failure;
		},
		get busy() {
			return busy;
		},
		clearFailure,
		retryLaunch,
		executeQuicklink,
		handleEnter: () => handleEnter(),
		activateItem: handleEnter,
		handleResetRanking,
		handleCopyDeeplink,
		handleConfigureCommand,
		handleEditAutomation,
		handleViewAutomationRuns,
		handleToggleAutomationEnabled,
		handleDuplicateAutomation,
		handleCopyAppName,
		handleCopyAppPath,
		handleHideApp,
		handleSetAlias
	};
}
