import { invoke } from '@tauri-apps/api/core';
import { frecencyStore } from './frecency.svelte';
import { legacyAppIds, resolveAppId, type App } from './app-identity';

export type { App } from './app-identity';

class AppsStore {
	rawApps = $state<App[]>([]);
	isLoading = $state(true);
	legacyIds = $derived(legacyAppIds(this.rawApps));
	hidden = $derived(new Set(frecencyStore.hiddenItemIds.map((id) => this.resolveId(id))));
	apps = $derived(this.rawApps.filter((app) => !this.hidden.has(app.id)));
	#request = 0;

	constructor() {
		void this.fetchApps().catch((e) => console.error('Failed to fetch installed apps:', e));
	}

	resolveId(value: string) {
		return resolveAppId(value, this.legacyIds);
	}

	async fetchApps(refresh = false) {
		const request = ++this.#request;
		this.isLoading = true;
		try {
			const apps = await invoke<App[]>(refresh ? 'refresh_apps' : 'get_installed_apps');
			if (request === this.#request) this.rawApps = apps;
		} finally {
			if (request === this.#request) this.isLoading = false;
		}
	}
}

export const appsStore = new AppsStore();
