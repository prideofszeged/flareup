import { spotifyCommands } from './spotify-commands';
import { createHash } from 'node:crypto';
import { spawn, execFile } from 'node:child_process';
import { homedir } from 'node:os';
import { promisify } from 'node:util';
import { picker } from './picker';

// Both bundles guard the platform before calling child_process. Bind only
// reviewed entry points. A changed build must fall back to normal diagnostics.
export function storeBridge(extension: string, command: string, source: string) {
	if (process.platform !== 'linux') return;
	const digest = () => createHash('sha256').update(source).digest('hex');
	if (
		extension === 'spotify-player' &&
		command === 'search' &&
		digest() === '35d2271013f1f9913aa051bbce9ce6eb2f715a537077e34c021880a4fd6407ba'
	)
		return 'spotifySearch';
	if (
		extension === 'color-picker' &&
		command === 'color-wheel' &&
		digest() === '751f05a8f1d1a73d6c5672033440e67e34fc7fba04e275479bcd33be796689fc'
	)
		return 'wheel';
	if (extension === 'spotify-player' && spotifyCommands[command] === digest()) return 'spotify';
	if (
		extension === 'ssh-manager' &&
		command === 'show' &&
		digest() === 'af1b325d0c01119ff08f1848b37c8304ad26c7adf273b9d8ce84891fdf1516ce'
	)
		return 'ssh';
	if (
		extension === 'color-picker' &&
		command === 'pick-color' &&
		digest() === '2a1850a1a3fdbbcf578ec29f8585ca83aeedeb7b7eaddd9d6264fe02607aceb4'
	)
		return 'picker';
}
export function adaptStoreCommand(extension: string, command: string, source: string) {
	switch (storeBridge(extension, command, source)) {
		case 'spotifySearch':
		case 'spotify':
			return 'module.exports.default = flareupNative.spotify(' + JSON.stringify(command) + ')';
		case 'ssh':
			return source.replace('await Tt(e)', 'await flareupNative.ssh(e,Ae)');
		case 'wheel':
			// Keep the Store wheel, format preferences and history. The detail renderer
			// cannot resolve asset paths relative to an extension.
			return pickerSource(
				source.replace('"![RGB Color Wheel](rgb-color-wheel.png)"', 'flareupNative.wheel()'),
				'ye'
			);
		case 'picker':
			return pickerSource(source, 'ge');
		default:
			return source;
	}
}

function pickerSource(source: string, helper: string) {
	return source
		.replace('await ' + helper + '("pick_color")', 'await flareupNative.pick()')
		.replace('require("raycast-cross-extension")', 'flareupNative.callbacks');
}
interface Connection {
	name: string;
	user?: string;
	address: string;
	port?: string;
	sshKey?: string;
	command?: string;
	config?: { file?: string };
}
export function sshArgs(item: Connection, onlyName = false) {
	const config = item.config?.file;
	const alias = !!config || onlyName;
	const target = alias ? item.name : item.address;
	const user = alias ? '' : item.user;
	if (
		typeof target !== 'string' ||
		!/^[a-zA-Z0-9_:][a-zA-Z0-9_.:%-]*$/.test(target) ||
		(user && !/^[a-zA-Z0-9_][a-zA-Z0-9_.-]*$/.test(user))
	)
		throw Error('Invalid SSH host or username');
	const args: string[] = [];
	if (config && config !== homedir() + '/.ssh/config') {
		if (!config.startsWith('/') || config.includes('\0'))
			throw Error('Expected an absolute SSH config path');
		args.push('-F', config);
	}
	if (!alias) {
		if (item.command) throw Error('Custom SSH commands are unsupported on Linux');
		if (item.port) {
			if (!/^\d{1,5}$/.test(item.port) || Number(item.port) < 1 || Number(item.port) > 65535)
				throw Error('Invalid SSH port');
			args.push('-p', String(item.port));
		}
		if (item.sshKey) {
			const key = item.sshKey.replace(/^~\//, homedir() + '/');
			if (!key.startsWith('/') || key.includes('\0'))
				throw Error('Expected an absolute SSH key path');
			args.push('-i', key);
		}
	}
	return [...args, '--', user ? user + '@' + target : target];
}
async function ssh(item: Connection, onlyName: boolean) {
	const args = sshArgs(item, onlyName);
	for (const [terminal, flag] of [
		['x-terminal-emulator', '-e'],
		['gnome-terminal', '--'],
		['xterm', '-e']
	] as const) {
		try {
			await new Promise<void>((resolve, reject) => {
				const child = spawn(terminal, [flag, '/usr/bin/ssh', ...args], {
					stdio: 'ignore',
					detached: true,
					shell: false
				});
				child.once('error', reject);
				child.once('spawn', () => {
					child.unref();
					resolve();
				});
			});
			return;
		} catch (e) {
			if ((e as NodeJS.ErrnoException).code !== 'ENOENT') throw e;
		}
	}
	throw Error('Install x-terminal-emulator, gnome-terminal or xterm to open SSH');
}
async function pick() {
	const { stdout } = await promisify(execFile)('/usr/bin/python3', ['-I', '-c', picker], {
		timeout: 125000
	});
	if (!stdout.trim()) return null;
	const rgb = JSON.parse(stdout);
	if (
		!Array.isArray(rgb) ||
		rgb.length !== 3 ||
		!rgb.every((n) => Number.isFinite(n) && n >= 0 && n <= 1)
	)
		throw Error('Invalid desktop color');
	return { colorSpace: 'srgb', red: rgb[0], green: rgb[1], blue: rgb[2], alpha: 1 };
}
export const flareupNative = {
	ssh,
	pick,
	callbacks: {
		async callbackLaunchCommand() {
			throw Error('Cross-extension callbacks are unsupported');
		}
	}
};
