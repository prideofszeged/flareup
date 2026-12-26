export type App = {
	id: string;
	name: string;
	comment?: string | null;
	exec: string;
	desktop_file: string;
	source: string;
	icon_path?: string | null;
};

// Older profiles used the full Exec line as the key. Resolve on read so
// missing or ambiguous preferences remain available if an app is reinstalled.
export function legacyAppIds(apps: App[]) {
	const ids = new Map<string, string>();
	const duplicates = new Set<string>();
	for (const app of apps) {
		if (ids.has(app.exec)) duplicates.add(app.exec);
		else ids.set(app.exec, app.id);
	}
	for (const key of duplicates) ids.delete(key);
	return ids;
}

export function resolveAppId(value: string, ids: Map<string, string>) {
	return value.startsWith('desktop:') ? value : (ids.get(value) ?? value);
}

export function appLabel(app: App) {
	return `${app.name} · ${app.source} (${app.id.slice('desktop:'.length)})`;
}
