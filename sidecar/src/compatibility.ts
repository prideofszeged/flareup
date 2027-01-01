import { linuxProcesses } from './linux';
import { createRequire, isBuiltin } from 'node:module';
import { resolveDependency } from './diagnostics';

import React from 'react';
import * as jsx from 'react/jsx-runtime';
import { getRaycastApi } from './api';
import { writeLog } from './io';

// SEA's injected require only resolves built-ins. Resolve Store subpath exports
// against the command, never against FlareUp's development dependencies.
export function createPluginRequire(entry: string) {
	const local = createRequire(entry);

	const api = getRaycastApi();
	return (name: string): unknown => {
		if (name === 'react') return React;
		if (name === 'react/jsx-runtime') return jsx;
		if (name === '@raycast/api' || name.startsWith('@raycast/api/')) return api;
		if (process.platform === 'linux' && (name === 'child_process' || name === 'node:child_process'))
			return linuxProcesses();
		if (isBuiltin(name)) return local(name);
		const target = resolveDependency(entry, name);
		writeLog('Resolved bundled dependency ' + name);
		return local(target);
	};
}
