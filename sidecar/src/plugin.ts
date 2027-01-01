import { spotify } from './spotify';
import React from 'react';
import { updateContainer } from './reconciler';
import { reportFailure, writeLog, writeOutput } from './io';
import { adaptStoreCommand, flareupNative } from './store-bridges';
import { createPluginRequire } from './compatibility';
import { inspect } from 'util';
import * as fs from 'fs';
import * as path from 'path';
import type { PluginInfo, Preference } from '@flareup/protocol';
import { environment } from './api/environment';
import { config } from './config';

import { aiContext, setCurrentPlugin } from './state';

export const loadPlugin = (pluginPath: string): string => {
	try {
		if (!fs.existsSync(pluginPath)) {
			throw new Error(`Plugin file not found: ${pluginPath}`);
		}
		return fs.readFileSync(pluginPath, 'utf-8');
	} catch (error) {
		writeLog(`Error loading plugin from ${pluginPath}: ${error}`);
		throw error;
	}
};

interface LaunchProps {
	arguments: Record<string, unknown>;
	launchType: typeof environment.launchType;
}

export const runPlugin = (
	pluginPath: string | undefined,
	mode: 'view' | 'no-view' = 'view',
	aiAccessStatus: boolean
): void => {
	let pluginName = 'unknown';
	let preferences: Preference[] = [];

	if (!pluginPath) {
		throw new Error('No plugin specified.');
	}

	aiContext.hasAccess = aiAccessStatus;
	const scriptText = loadPlugin(pluginPath);

	const pluginDir = path.dirname(pluginPath);
	const packageJsonPath = path.join(pluginDir, 'package.json');

	if (fs.existsSync(packageJsonPath)) {
		try {
			const packageJson = JSON.parse(fs.readFileSync(packageJsonPath, 'utf-8'));
			pluginName = packageJson.name || path.basename(pluginDir);
			const pluginPreferences = packageJson.preferences || [];
			const allCommandPreferences = (packageJson.commands || []).flatMap(
				(cmd: { preferences?: Preference[] }) => cmd.preferences || []
			);
			preferences = [...pluginPreferences, ...allCommandPreferences];
		} catch (error) {
			writeLog(`Error reading plugin package.json: ${error}`);
		}
	}

	environment.assetsPath = path.join(config.pluginsDir, pluginName, 'assets');
	environment.extensionName = pluginName;
	environment.commandName = path.basename(pluginPath, '.js');

	setCurrentPlugin(pluginName, preferences);

	const pluginModule = {
		exports: {} as {
			default: React.ComponentType<LaunchProps> | ((props: LaunchProps) => Promise<void>) | null;
		}
	};

	const adapted = adaptStoreCommand(pluginName, environment.commandName, scriptText);
	const scriptFunction = new Function(
		'require',
		'module',
		'exports',
		'React',
		'console',
		...(adapted === scriptText ? [] : ['flareupNative']),
		adapted
	);

	const mockConsole = {
		log: (...args: unknown[]) => {
			writeLog('[plugin] log: ' + args.map((arg) => inspect(arg, { depth: null })).join(' '));
		},
		warn: (...args: unknown[]) => {
			writeLog('[plugin] warn: ' + args.map((arg) => inspect(arg, { depth: null })).join(' '));
		},
		error: (...args: unknown[]) => {
			writeLog('[plugin] error: ' + args.map((arg) => inspect(arg, { depth: null })).join(' '));
		}
	};

	try {
		scriptFunction(
			createPluginRequire(path.resolve(pluginPath)),
			pluginModule,
			pluginModule.exports,
			React,
			mockConsole,
			...(adapted === scriptText
				? []
				: [
						{
							...flareupNative,
							spotify,
							wheel: () =>
								'![RGB Color Wheel](data:image/png;base64,' +
								fs.readFileSync(path.join(pluginDir, 'assets', 'rgb-color-wheel.png'), 'base64') +
								')'
						}
					])
		);
	} catch (error) {
		if (
			pluginName === 'spotify-player' &&
			process.platform === 'linux' &&
			error instanceof Error &&
			error.message.includes("Cannot find module 'react'")
		) {
			writeLog(error.message);
			throw Error(
				'This Spotify command requires the Raycast runtime. Try Now Playing or the desktop playback commands.'
			);
		}
		throw error;
	}
	const PluginRoot = pluginModule.exports.default;

	if (!PluginRoot) {
		throw new Error('Plugin did not export a default component.');
	}

	const launchProps: LaunchProps = {
		arguments: {},
		launchType: environment.launchType
	};

	if (mode === 'no-view') {
		if (typeof PluginRoot === 'function') {
			Promise.resolve((PluginRoot as (props: LaunchProps) => Promise<void>)(launchProps))
				.then(() => {
					writeLog('No-view command finished.');
					writeOutput({ type: 'go-back-to-plugin-list', payload: {} });
				})
				.catch((e) => {
					writeLog(`No-view command failed: ${e}`);
					reportFailure(e);
					writeOutput({ type: 'go-back-to-plugin-list', payload: {} });
				});
		} else {
			throw new Error('No-view command did not export a default function.');
		}
	} else {
		writeLog('Plugin loaded. Initializing React render...');
		const AppElement = React.createElement(
			PluginRoot as React.ComponentType<LaunchProps>,
			launchProps
		);
		updateContainer(AppElement, () => {
			writeLog('Initial render complete');
		});
	}
};
