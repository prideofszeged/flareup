import * as cp from 'node:child_process';
import { readFileSync } from 'node:fs';
import { EventEmitter } from 'node:events';
import { inhibitor } from './inhibitor';
import { writeLog } from './io';

const helper = ['/usr/bin/python3', '-I', '-c', inhibitor];
const prefix = helper.join('\0') + '\0';
export function sleepRequest(args: string[]) {
	let flags = 0,
		seconds = 0,
		pid = 0;
	for (let i = 0; i < args.length; i++) {
		const arg = args[i]!;
		if (arg === '-t' || arg === '-w') {
			const value = args[++i] ?? '';
			if (!/^\d+$/.test(value) || Number(value) > 2147483647 || Number(value) < 1)
				throw Error('Invalid caffeinate duration or PID');
			if (arg === '-t') seconds = Number(value);
			else pid = Number(value);
		} else if (/^-[dium]+$/.test(arg)) {
			if (arg.includes('d') || arg.includes('u')) flags |= 8;
			if (arg.includes('i')) flags |= 4;
			// Linux has no separate drive assertion. Accept -m only alongside idle/suspend.
		} else throw Error('Unsupported caffeinate argument: ' + arg);
	}
	if (!flags && args.some((arg) => /^-m+$/.test(arg)))
		throw Error('Disk-only inhibition is unavailable');
	return [flags || 4, seconds, pid].map(String);
}

// Coffee waits for spawn before storing ownership. Delay success until the
// session manager actually grants the inhibitor. Do not claim success on ENOENT.
function keepAwake(args: string[]) {
	const child = cp.spawn(helper[0]!, [...helper.slice(1), ...sleepRequest(args)], {
		detached: true,
		stdio: ['ignore', 'pipe', 'ignore']
	});
	const result = Object.assign(new EventEmitter(), {
		pid: child.pid,
		kill: child.kill.bind(child),
		unref: () => {
			child.unref();
		},
		ref: () => child.ref()
	});
	let pending = true;
	function fail() {
		if (!pending) return;
		pending = false;
		clearTimeout(timer);
		child.kill();
		result.emit(
			'error',
			Error('Could not inhibit sleep. Check python3-gi and your GNOME or Cinnamon session.')
		);
	}
	const timer = setTimeout(fail, 6000);
	child.once('error', fail);

	child.stdout.once('data', (chunk) => {
		if (!pending) return;
		if (String(chunk).trim() !== 'ready') return fail();
		pending = false;
		clearTimeout(timer);
		child.stdout.destroy();
		result.emit('spawn');
	});
	child.once('exit', (code, signal) => {
		fail();
		result.emit('exit', code, signal);
	});
	child.once('close', (code, signal) => result.emit('close', code, signal));
	return result;
}

// Translate only our own helper's identity. Preserve the kernel's PID, UID
// and start time, which the extension rechecks before signalling its session.
function translateIdentity(line: string) {
	const match = /^(\s*(\d+)\s+\d+\s+\w+\s+\w+\s+\d+\s+[\d:]+\s+\d+\s+)python3$/.exec(line);
	if (match) {
		try {
			if (readFileSync('/proc/' + match[2] + '/cmdline', 'utf8').startsWith(prefix))
				return match[1] + '/usr/bin/caffeinate';
		} catch {
			/* exited between ps and proc lookup */
		}
	}
	return line;
}

// Translate argument vectors, never rewrite shell strings or interpolate input.
export function mapCommand(
	file: string,
	rest: unknown[],
	wayland = !!process.env.WAYLAND_DISPLAY
): [string, ...unknown[]] {
	const tool = file.replace(/^\/usr\/bin\//, '');
	if (!['pbcopy', 'pbpaste', 'open'].includes(tool)) return [file, ...rest];
	const args = Array.isArray(rest[0]) ? rest[0] : [];
	const tail = Array.isArray(rest[0]) ? rest.slice(1) : rest;
	if (tool === 'open') {
		if (args.length !== 1 || typeof args[0] !== 'string' || args[0].startsWith('-'))
			throw Error('Linux open requires a single URL or path');
		return ['xdg-open', args, ...tail];
	}
	if (args.length) throw Error('Unsupported clipboard options');
	if (wayland)
		return tool === 'pbcopy' ? ['wl-copy', [], ...tail] : ['wl-paste', ['--no-newline'], ...tail];
	return ['xclip', ['-selection', 'clipboard', tool === 'pbcopy' ? '-in' : '-out'], ...tail];
}
export function linuxProcesses() {
	return {
		...cp,
		spawnSync(file: string, ...rest: unknown[]) {
			return Reflect.apply(cp.spawnSync, cp, mapCommand(file, rest));
		},
		execFileSync(file: string, ...rest: unknown[]) {
			return Reflect.apply(cp.execFileSync, cp, mapCommand(file, rest));
		},
		spawn(file: string, ...rest: unknown[]) {
			if (file === 'caffeinate' || file === '/usr/bin/caffeinate') {
				writeLog('Linux adapter: caffeinate → GNOME session inhibitor');
				return keepAwake(Array.isArray(rest[0]) ? rest[0] : []);
			}
			return Reflect.apply(cp.spawn, cp, mapCommand(file, rest));
		},
		execFile(file: string, ...rest: unknown[]) {
			const [args, options, done] = rest;
			if (
				file === '/bin/ps' &&
				Array.isArray(args) &&
				args.at(-1) === 'pid=,uid=,lstart=,comm=' &&
				typeof done === 'function'
			) {
				return cp.execFile(
					file,
					args,
					{ ...(options as cp.ExecFileOptions), encoding: 'utf8' },
					(err, out, stderr) => done(err, out.split('\n').map(translateIdentity).join('\n'), stderr)
				);
			}
			return Reflect.apply(cp.execFile, cp, mapCommand(file, rest));
		}
	};
}
