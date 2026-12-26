import type { ImageLike, PluginInfo } from '@flare/protocol';
import { appsStore } from './apps.svelte';
import { uiStore } from '$lib/ui.svelte';
import { sidecarService } from '$lib/sidecar.svelte';
import type { Quicklink } from './quicklinks.svelte';
import { invoke } from '@tauri-apps/api/core';
import { extensionsStore } from './components/extensions/store.svelte';
import { fetch } from '@tauri-apps/plugin-http';
import { ExtensionSchema, type Extension } from '$lib/store';
import { settingsStore } from '$lib/settings.svelte';

export type Snippet = {
	id: number;
	name: string;
	keyword: string;
	content: string;
	createdAt: string;
	updatedAt: string;
	timesUsed: number;
	lastUsedAt: string;
};

export type ViewState =
	| 'command-palette'
	| 'plugin-running'
	| 'settings'
	| 'extensions-store'
	| 'clipboard-history'
	| 'search-snippets'
	| 'quicklink-form'
	| 'create-snippet-form'
	| 'import-snippets'
	| 'file-search'
	| 'ai-chat'
	| 'downloads'
	| 'automations'
	| 'automation-detail'
	| 'automation-run-detail'
	| 'quick-ai'
	| 'jump-mode'
	| 'process-manager'
	| 'quick-kill';

type OauthState = {
	url: string;
	providerName: string;
	providerIcon?: ImageLike;
	description?: string;
} | null;

class ViewManager {
	currentView = $state<ViewState>('command-palette');
	quicklinkToEdit = $state<Quicklink | undefined>(undefined);
	snippetToEdit = $state<Snippet | undefined>(undefined);
	// eslint-disable-next-line @typescript-eslint/no-explicit-any -- Flexible import format
	snippetsForImport = $state<any[] | null>(null);
	commandToConfirm = $state<PluginInfo | null>(null);
	pluginToSelectInSettings = $state<string | undefined>(undefined);
	extensionToSelect = $state<Extension | null>(null);
	selectedAutomationId = $state<string | null>(null);
	selectedAutomationRunId = $state<string | null>(null);

	oauthState: OauthState = $state(null);
	oauthStatus: 'initial' | 'authorizing' | 'success' | 'error' = $state('initial');

	// Quick AI state
	quickAiPrompt = $state('');
	quickAiSelection = $state('');
	quickAiResponse = $state('');

	showCommandPalette = () => {
		this.currentView = 'command-palette';
		uiStore.setCurrentRunningPlugin(null);
		this.snippetsForImport = null;
		this.commandToConfirm = null;
		this.pluginToSelectInSettings = undefined;
	};

	showSettings = (pluginName?: string) => {
		this.currentView = 'settings';
		this.pluginToSelectInSettings = pluginName;
	};

	showExtensions = (extension?: Extension) => {
		this.currentView = 'extensions-store';
		this.extensionToSelect = extension ?? null;
	};

	showClipboardHistory = () => {
		this.currentView = 'clipboard-history';
	};

	showSearchSnippets = () => {
		this.currentView = 'search-snippets';
	};

	showQuicklinkForm = (quicklink?: Quicklink) => {
		this.quicklinkToEdit = quicklink;
		this.currentView = 'quicklink-form';
	};

	showSnippetForm = (snippet?: Snippet) => {
		this.snippetToEdit = snippet;
		this.currentView = 'create-snippet-form';
	};

	// eslint-disable-next-line @typescript-eslint/no-explicit-any -- Flexible import format
	showImportSnippets = (snippets?: any[]) => {
		this.snippetsForImport = snippets ?? null;
		this.currentView = 'import-snippets';
	};

	showFileSearch = () => {
		this.currentView = 'file-search';
	};

	showJumpMode = () => {
		this.currentView = 'jump-mode';
	};

	initialAiPrompt: string | null = null;
	showAiChat = (initialPrompt?: string) => {
		this.initialAiPrompt = initialPrompt ?? null;
		this.currentView = 'ai-chat';
	};

	showDownloads = () => {
		this.currentView = 'downloads';
	};

	showAutomations = () => {
		this.currentView = 'automations';
		this.selectedAutomationId = null;
		this.selectedAutomationRunId = null;
	};

	showAutomationDetail = (id: string) => {
		this.selectedAutomationId = id;
		this.selectedAutomationRunId = null;
		this.currentView = 'automation-detail';
	};

	showAutomationRun = (runId: string, automationId?: string) => {
		if (automationId) {
			this.selectedAutomationId = automationId;
		}
		this.selectedAutomationRunId = runId;
		this.currentView = 'automation-run-detail';
	};

	showProcessManager = () => {
		this.currentView = 'process-manager';
	};

	showQuickKill = () => {
		this.currentView = 'quick-kill';
	};

	showQuickAi = (prompt: string, selection: string = '') => {
		this.quickAiPrompt = prompt;
		this.quickAiSelection = selection;
		this.currentView = 'quick-ai';
	};

	hideQuickAi = () => {
		this.quickAiPrompt = '';
		this.quickAiSelection = '';
		this.showCommandPalette();
	};

	runPlugin = async (
		plugin: PluginInfo & { updatedAt?: string },
		activation?: { typedAliasQuery?: string; source?: 'manual' | 'external' }
	) => {
		if (plugin.pluginPath.startsWith('automation:run:')) {
			if (activation?.source === 'external') {
				console.warn('[Automation] Ignored non-manual automation activation');
				return;
			}
			const id = plugin.pluginPath.slice('automation:run:'.length);
			try {
				// Rust checks the current saved revision and trigger policy at dispatch.
				if (!plugin.updatedAt) throw new Error('Refresh the automation list');
				if (activation?.typedAliasQuery !== undefined) {
					if (!settingsStore.settings.automationEnableTypedTriggers)
						throw new Error('Typed triggers disabled');
					await invoke('automation_run_typed', {
						id,
						alias: activation.typedAliasQuery.trim(),
						revision: plugin.updatedAt
					});
				} else {
					await invoke('automation_run_now', { id, input: null, revision: plugin.updatedAt });
				}
				await invoke('show_hud', { title: `Running: ${plugin.title}` });
			} catch (error) {
				console.error('[ERROR] Automation run failed:', error);
				await invoke('show_hud', { title: `Failed: ${plugin.title}` });
			}
			return;
		}

		switch (plugin.pluginPath) {
			case 'builtin:refresh-apps': {
				try {
					await appsStore.fetchApps(true);
					await invoke('show_hud', { title: `Refreshed ${appsStore.apps.length} applications` });
				} catch (error) {
					await invoke('show_hud', { title: `Refresh failed: ${String(error)}` });
				}
				break;
			}
			case 'builtin:store':
				this.showExtensions();
				return;
			case 'builtin:history':
				this.showClipboardHistory();
				return;
			case 'builtin:search-snippets':
				this.showSearchSnippets();
				return;
			case 'builtin:create-quicklink':
				this.showQuicklinkForm();
				return;
			case 'builtin:create-snippet':
				this.showSnippetForm();
				return;
			case 'builtin:import-snippets':
				this.showImportSnippets();
				return;
			case 'builtin:file-search':
				this.showFileSearch();
				return;
			case 'builtin:jump-mode':
				this.showJumpMode();
				return;
			case 'builtin:ai-chat':
				this.showAiChat();
				return;
			case 'builtin:downloads':
				this.showDownloads();
				return;
			case 'builtin:automations':
				this.showAutomations();
				return;
			case 'builtin:process-manager':
				this.showProcessManager();
				return;
			case 'builtin:quick-kill':
				this.showQuickKill();
				return;
			case 'builtin:open-latest-download':
				try {
					const latest = await invoke<{ name: string; path: string } | null>(
						'downloads_get_latest'
					);
					if (latest) {
						await invoke('downloads_open_file', { path: latest.path });
						await invoke('show_hud', { title: `Opened: ${latest.name}` });
					} else {
						await invoke('show_hud', { title: 'No downloads found' });
					}
				} catch (error) {
					console.error('[ERROR] Open latest download failed:', error);
					await invoke('show_hud', { title: 'Failed to open download' });
				}
				return;
			case 'builtin:copy-latest-download':
				try {
					const path = await invoke<string>('downloads_copy_latest');
					// Copy to clipboard
					await invoke('clipboard_copy', { text: path });
					// Extract filename from path for display
					const filename = path.split('/').pop() || path;
					await invoke('show_hud', { title: `Copied: ${filename}` });
				} catch (error) {
					console.error('[ERROR] Copy latest download failed:', error);
					await invoke('show_hud', { title: 'No downloads found' });
				}
				return;
			case 'builtin:settings':
				this.showSettings();
				return;
			// System commands
			case 'builtin:lock-screen':
				try {
					await invoke('execute_power_command', { command: 'lock' });
				} catch (error) {
					console.error('[ERROR] Lock screen failed:', error);
				}
				return;
			case 'builtin:sleep':
				await invoke('execute_power_command', { command: 'sleep' });
				return;
			case 'builtin:shutdown': {
				// Show confirmation dialog
				const shutdownConfirm = confirm('Are you sure you want to shut down your computer?');
				if (shutdownConfirm) {
					await invoke('execute_power_command', { command: 'shutdown' });
				}
				return;
			}
			case 'builtin:restart': {
				// Show confirmation dialog
				const restartConfirm = confirm('Are you sure you want to restart your computer?');
				if (restartConfirm) {
					await invoke('execute_power_command', { command: 'restart' });
				}
				return;
			}
			case 'builtin:volume-up':
				await invoke('volume_up');
				return;
			case 'builtin:volume-down':
				await invoke('volume_down');
				return;
			case 'builtin:toggle-mute':
				await invoke('toggle_mute');
				return;
			case 'builtin:empty-trash': {
				// Show confirmation dialog
				const trashConfirm = confirm(
					'Are you sure you want to permanently delete all items in trash?'
				);
				if (trashConfirm) {
					const count = await invoke<number>('empty_trash');
					await invoke('show_hud', { title: `Removed ${count} items from trash` });
				}
				return;
			}
			// Window management
			case 'builtin:snap-left':
				await invoke('snap_active_window', { position: 'leftHalf' });
				return;
			case 'builtin:snap-right':
				await invoke('snap_active_window', { position: 'rightHalf' });
				return;
			case 'builtin:snap-top':
				await invoke('snap_active_window', { position: 'topHalf' });
				return;
			case 'builtin:snap-bottom':
				await invoke('snap_active_window', { position: 'bottomHalf' });
				return;
			case 'builtin:snap-top-left':
				await invoke('snap_active_window', { position: 'topLeftQuarter' });
				return;
			case 'builtin:snap-top-right':
				await invoke('snap_active_window', { position: 'topRightQuarter' });
				return;
			case 'builtin:snap-bottom-left':
				await invoke('snap_active_window', { position: 'bottomLeftQuarter' });
				return;
			case 'builtin:snap-bottom-right':
				await invoke('snap_active_window', { position: 'bottomRightQuarter' });
				return;
			case 'builtin:center-window':
				await invoke('snap_active_window', { position: 'center' });
				return;
			case 'builtin:maximize-window':
				await invoke('snap_active_window', { position: 'maximize' });
				return;
			case 'builtin:almost-maximize':
				await invoke('snap_active_window', { position: 'almostMaximize' });
				return;
			case 'builtin:toggle-floating-notes':
				await invoke('toggle_floating_notes_window');
				return;
		}

		// Debug logging for plugin execution
		console.log('[ViewManager] Running plugin:', {
			pluginPath: plugin.pluginPath,
			commandName: plugin.commandName,
			title: plugin.title,
			pluginName: plugin.pluginName,
			mode: plugin.mode
		});

		uiStore.setCurrentRunningPlugin(plugin);

		const hasAiAccess = await invoke<boolean>('ai_can_access');

		sidecarService.dispatchEvent('run-plugin', {
			pluginPath: plugin.pluginPath,
			commandName: plugin.commandName,
			mode: plugin.mode,
			aiAccessStatus: hasAiAccess
		});

		if (plugin.mode !== 'no-view') {
			uiStore.resetForNewPlugin();
			this.currentView = 'plugin-running';
		} else {
			console.log('[ViewManager] Plugin has no-view mode, will run in background via sidecar');
		}
	};

	handleOauthSignIn = () => {
		if (this.oauthState?.url) {
			this.oauthStatus = 'authorizing';
		}
	};

	handleDeepLink = async (url: string, allPlugins: PluginInfo[]) => {
		try {
			const urlObj = new URL(url);
			if (urlObj.protocol === 'raycast:') {
				if (urlObj.host === 'extensions') {
					const parts = urlObj.pathname.split('/').filter(Boolean);
					if (parts.length === 2) {
						const [author, extensionSlug] = parts;

						this.showExtensions();
						extensionsStore.isLoading = true;

						try {
							const res = await fetch(
								`https://backend.raycast.com/api/v1/extensions/${author}/${extensionSlug}`
							);
							if (!res.ok) throw new Error(`Search failed: ${res.status}`);
							const parsed = ExtensionSchema.parse(await res.json());

							this.extensionToSelect = parsed;
						} catch (e) {
							console.error('Failed to fetch extension from deeplink', e);
							extensionsStore.searchText = extensionSlug;
						} finally {
							extensionsStore.isLoading = false;
						}
						return;
					}
					if (parts.length === 3) {
						const [authorOrOwner, extensionName, commandName] = parts;

						const foundPlugin = allPlugins.find((p) => {
							if (authorOrOwner === 'raycast') {
								return (
									p.owner === 'raycast' &&
									p.pluginName === extensionName &&
									p.commandName === commandName
								);
							} else {
								const authorMatch =
									(typeof p.author === 'string' && p.author === authorOrOwner) ||
									(typeof p.author === 'object' && p.author?.name === authorOrOwner);
								const ownerMatch = p.owner === authorOrOwner;
								return (
									(authorMatch || ownerMatch) &&
									p.pluginName === extensionName &&
									p.commandName === commandName
								);
							}
						});

						if (foundPlugin) {
							this.commandToConfirm = foundPlugin;
						} else {
							console.error('Command from deeplink not found:', url);
						}
					}
				} else if (urlObj.host === 'snippets' && urlObj.pathname === '/import') {
					const snippetParams = urlObj.searchParams.getAll('snippet');
					const snippets = snippetParams
						.map((param) => {
							try {
								return JSON.parse(param);
							} catch (e) {
								console.error('Failed to parse snippet JSON:', e);
								return null;
							}
						})
						.filter((s): s is object => s !== null);

					this.showImportSnippets(snippets.length > 0 ? snippets : undefined);
				} else if (urlObj.host === 'oauth' || urlObj.pathname.startsWith('/redirect')) {
					const params = urlObj.searchParams;
					const code = params.get('code');
					const state = params.get('state');

					if (this.oauthState) {
						this.oauthStatus = 'success';
						setTimeout(() => {
							this.oauthState = null;
							this.oauthStatus = 'initial';
						}, 2000);
					}

					if (code && state) {
						sidecarService.dispatchEvent('oauth-authorize-response', { code, state });
					} else {
						const error = params.get('error') || 'Unknown OAuth error';
						const errorDescription = params.get('error_description');
						sidecarService.dispatchEvent('oauth-authorize-response', {
							state,
							error: `${error}: ${errorDescription}`
						});
					}
				} else {
					switch (urlObj.host) {
						case 'extensions':
							this.showExtensions();
							break;
						default:
							this.showCommandPalette();
					}
				}
			}
		} catch (error) {
			console.error('Error parsing deep link:', error);
			this.showCommandPalette();
		}
	};

	confirmRunCommand = () => {
		if (this.commandToConfirm) {
			this.runPlugin(this.commandToConfirm, { source: 'external' });
			this.commandToConfirm = null;
		}
	};

	cancelRunCommand = () => {
		this.commandToConfirm = null;
	};
}

export const viewManager = new ViewManager();
