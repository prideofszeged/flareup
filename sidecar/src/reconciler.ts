import Reconciler from 'react-reconciler';
import type React from 'react';
import { root, setCurrentRootElement } from './state';
import { hostConfig } from './hostConfig';
import { reportFailure, writeLog } from './io';

const reconciler = Reconciler(hostConfig);

const onRecoverableError = (error: Error) => {
	writeLog(`--- REACT RECOVERABLE ERROR ---`);
	reportFailure(error);
	writeLog(`Stack: ${error.stack}`);
};

export const container = reconciler.createContainer(
	root,
	0, // LegacyRoot
	null,
	false,
	null,

	'',
	onRecoverableError,
	null
);

export const updateContainer = (element: React.ReactElement, callback?: () => void) => {
	setCurrentRootElement(element);
	reconciler.updateContainer(element, container, null, callback);
};

export const batchedUpdates = (callback: () => void) => {
	reconciler.batchedUpdates(callback, null);
};
