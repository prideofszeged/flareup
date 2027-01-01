import { createHash, randomUUID } from 'node:crypto';
import { mkdirSync, readFileSync, writeFileSync, renameSync, readdirSync, rmSync } from 'node:fs';
import { join } from 'node:path';
import { config } from '../config';

const digest = (key: string) => createHash('sha256').update(key).digest('hex');

// A separate atomic record per key prevents concurrent commands overwriting
// unrelated state. In particular, session ownership must survive host restarts.
export function createLocalStorage(extension: string) {
	const dir = join(config.dataDir, 'extension-storage', digest(extension));
	mkdirSync(dir, { recursive: true, mode: 0o700 });
	const file = (key: string) => join(dir, digest(key) + '.json');
	const files = () => readdirSync(dir).filter((name) => /^[a-f0-9]{64}\.json$/.test(name));
	function read(path: string) {
		try {
			return JSON.parse(readFileSync(path, 'utf8'));
		} catch (e) {
			if ((e as NodeJS.ErrnoException).code !== 'ENOENT') throw e;
		}
	}
	return {
		async getItem(key: string) {
			return read(file(key))?.value;
		},
		async setItem(key: string, value: string | boolean | number) {
			const temp = join(dir, randomUUID());
			try {
				writeFileSync(temp, JSON.stringify({ key, value }), { flag: 'wx', mode: 0o600 });
				renameSync(temp, file(key));
			} finally {
				rmSync(temp, { force: true });
			}
		},
		async allItems() {
			const result = Object.create(null);
			for (const name of files()) {
				const item = read(join(dir, name));
				if (item) result[item.key] = item.value;
			}
			return result;
		},
		async removeItem(key: string) {
			rmSync(file(key), { force: true });
		},
		async clear() {
			for (const name of files()) rmSync(join(dir, name), { force: true });
		}
	};
}
