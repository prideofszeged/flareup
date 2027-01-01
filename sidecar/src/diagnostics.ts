import { storeBridge } from './store-bridges';
import { createRequire, isBuiltin } from 'node:module';
import { accessSync, constants, readFileSync, realpathSync } from 'node:fs';
import { dirname, join, sep, resolve } from 'node:path';

export function resolveDependency(entry: string, name: string) {
	const root = join(realpathSync(dirname(entry)), 'node_modules') + sep;
	let target;
	try {
		target = realpathSync(createRequire(entry).resolve(name));
	} catch {
		throw new Error('Missing bundled dependency ' + name + '. Reinstall the complete extension.');
	}
	if (!target.startsWith(root))
		throw new Error('Dependency outside extension node_modules: ' + name);
	return target;
}

export function provided(name: string) {
	return (
		isBuiltin(name) ||
		name === 'react' ||
		name === 'react/jsx-runtime' ||
		name === '@raycast/api' ||
		name.startsWith('@raycast/api/')
	);
}

function installed(tool: string) {
	return (process.env.PATH ?? '').split(':').some((dir) => {
		if (!dir) return false;
		try {
			accessSync(join(dir, tool), constants.X_OK);
			return true;
		} catch {
			return false;
		}
	});
}

// Read-only preflight. Static imports can be conditional and computed ones
// can be invisible. Never evaluate an extension to produce this report.
export function inspectExtension(directory: string) {
	const root = resolve(directory);
	const manifest = JSON.parse(readFileSync(join(root, 'package.json'), 'utf8'));
	return manifest.commands.map(({ name, mode }: { name: string; mode: string }) => {
		const entry = join(root, name + '.js');
		const dependencies = new Set<string>(),
			warnings = new Set<string>(),
			adapters = new Set<string>();
		try {
			if (!/^[\w.-]+$/.test(name)) throw Error('Invalid command name');
			const code = readFileSync(entry, 'utf8');
			const bridge = storeBridge(manifest.name, name, code);
			if (bridge === 'spotifySearch')
				return {
					name,
					mode,
					dependencies: [],
					adapters: ['Spotify Search → web player'],
					warnings: []
				};
			if (bridge === 'spotify') {
				adapters.add('Spotify desktop → MPRIS (python3-gi)');
				return { name, mode, dependencies: [], adapters: [...adapters], warnings: [] };
			}
			if (manifest.name === 'spotify-player')
				warnings.add('No reviewed Linux playback adapter for this Spotify command');
			if (bridge === 'ssh') adapters.add('Open Connection → Linux terminal and OpenSSH');
			if (bridge === 'wheel') adapters.add('Color Wheel → X11 or desktop portal (python3-gi)');
			if (bridge === 'picker') adapters.add('Pick Color → X11 or desktop portal (python3-gi)');
			for (const match of code.matchAll(/\brequire\(\s*["']([^"']+)["']\s*\)/g)) {
				const key = match[1]!;
				if (provided(key)) continue;
				try {
					resolveDependency(entry, key);
					dependencies.add(key);
				} catch (e) {
					warnings.add(String(e));
				}
			}
			if (mode !== 'view' && mode !== 'no-view') warnings.add('Unsupported command mode: ' + mode);
			const mentions = (tool: string) => new RegExp(`["'](?:/usr/bin/)?${tool}["']`).test(code);
			if (
				bridge !== 'wheel' &&
				bridge !== 'picker' &&
				(code.includes('compiled_raycast_swift') || code.includes('compiled_raycast_rust'))
			)
				warnings.add('Check bundled native helpers for a Linux executable');
			if (
				code.includes('getApplications') &&
				/[`"'](?!https?:|file:)[a-z][a-z0-9+.-]*:\/\//i.test(code)
			)
				warnings.add('May require a separate desktop application');
			if (mentions('caffeinate'))
				adapters.add('caffeinate → GNOME/Cinnamon session manager (python3-gi, idle/suspend only)');
			for (const tool of ['pbcopy', 'pbpaste', 'open']) {
				if (!mentions(tool)) continue;
				const linux =
					tool === 'open'
						? 'xdg-open'
						: process.env.WAYLAND_DISPLAY
							? tool === 'pbcopy'
								? 'wl-copy'
								: 'wl-paste'
							: 'xclip';
				adapters.add(tool + ' → ' + linux + ' (direct calls only)');
				if (!installed(linux)) warnings.add('Install ' + linux + ' for ' + tool);
			}
			for (const tool of ['pmset', 'osascript', 'lsappinfo', 'sips', 'afplay', 'say', 'mdfind']) {
				if (bridge === 'ssh' && tool === 'osascript') continue;
				if (mentions(tool) || code.includes('/usr/bin/' + tool))
					warnings.add('May require unsupported macOS tool: ' + tool);
			}
		} catch (e) {
			warnings.add(String(e));
		}
		return {
			name,
			mode,
			dependencies: [...dependencies],
			adapters: [...adapters],
			warnings: [...warnings]
		};
	});
}
