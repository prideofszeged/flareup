import { Form } from './api/components/form';
import { open } from './api/environment';
import { execFile } from 'node:child_process';
import { promisify } from 'node:util';
import React, { createElement as h } from 'react';
import { Clipboard } from './api/clipboard';
import { showHUD } from './api/hud';
import { List } from './api/components/list';
import { Action, ActionPanel } from './api/components/actions';
import { mpris } from './mpris';

type Track = { title: string; artist: string; url: string };
async function request(command: string): Promise<Track | { message: string }> {
	let output;
	try {
		output = await promisify(execFile)('/usr/bin/python3', ['-I', '-c', mpris, command], {
			timeout: 8500
		});
	} catch {
		throw Error('Spotify control failed. Check python3-gi and your desktop session.');
	}
	const data = JSON.parse(output.stdout);
	if (data.error) throw Error(data.error);
	return data;
}
async function perform(command: string) {
	const result = await request(command);
	if ('message' in result) return showHUD(result.message);
	const description = [result.title, result.artist].filter(Boolean).join(' · ');
	if (command === 'current-track') return showHUD(description);
	let value = description;
	if (command === 'copyUrl' || command === 'copyEmbed') {
		const match =
			/^(?:spotify:|https:\/\/open\.spotify\.com\/)(track|episode)[:/]([a-zA-Z0-9]+)(?:\?.*)?$/.exec(
				result.url
			);
		if (!match) throw Error('Spotify did not provide a track or episode URL');
		const path = match[1] + '/' + match[2];
		value =
			command === 'copyUrl'
				? 'https://open.spotify.com/' + path
				: '<iframe src="https://open.spotify.com/embed/' +
					path +
					'" width="100%" height="152" title="Spotify" loading="lazy"></iframe>';
	}
	await Clipboard.copy(value);
	await showHUD(
		command === 'copyUrl'
			? 'Copied Spotify URL'
			: command === 'copyEmbed'
				? 'Copied Spotify embed code'
				: 'Copied track and artist'
	);
}

const actions = {
	togglePlayPause: 'Toggle Play/Pause',
	next: 'Next',
	previous: 'Previous',
	replay: 'Replay',
	refresh: 'Refresh Now Playing',
	copyUrl: 'Copy URL',
	copyArtistAndTitle: 'Copy Artist and Title'
};
function NowPlaying() {
	const [track, setTrack] = React.useState<Track | string>();
	// The host can outlive the visible launcher. Avoid polling in the background.
	const [revision, refresh] = React.useReducer((n: number) => n + 1, 0);
	React.useEffect(() => {
		let active = true;
		request('nowPlaying')
			.then((result) => {
				if (active && 'title' in result) setTrack(result);
			})
			.catch((e: Error) => {
				if (active) setTrack(e.message);
			});
		return () => {
			active = false;
		};
	}, [revision]);
	async function run(key: string) {
		if (key !== 'refresh') await perform(key);
		if (!key.startsWith('copy')) refresh();
	}
	const panel = h(
		ActionPanel,
		null,
		...Object.entries(actions).map(([key, title]) =>
			h(Action, { key, title, onAction: () => run(key) })
		)
	);
	const { Item, EmptyView } = List as typeof List & { Item: typeof List; EmptyView: typeof List };
	return h(
		List,
		{ isLoading: track === undefined },
		typeof track === 'object'
			? h(Item, { title: track.title, subtitle: track.artist, actions: panel })
			: h(EmptyView, {
					title: track ?? 'Checking Spotify…',
					actions: track
						? h(ActionPanel, null, h(Action, { title: 'Retry', onAction: refresh }))
						: undefined
				})
	);
}
function Search() {
	const { TextField } = Form as typeof Form & { TextField: typeof Form };
	const { SubmitForm } = Action as typeof Action & { SubmitForm: typeof Action };
	async function onSubmit(values: { query?: string }) {
		const query = values.query?.trim();
		if (!query || query === '.' || query === '..') return showHUD('Enter a Spotify search');
		await open('https://open.spotify.com/search/' + encodeURIComponent(query));
	}
	return h(
		Form,
		{
			actions: h(ActionPanel, null, h(SubmitForm, { title: 'Search Spotify in Browser', onSubmit }))
		},
		h(TextField, {
			id: 'query',
			title: 'Spotify Search',
			placeholder: 'Song, artist, album or podcast'
		})
	);
}
export function spotify(command: string) {
	if (command === 'search') return Search;
	return command === 'nowPlaying' ? NowPlaying : () => perform(command);
}
