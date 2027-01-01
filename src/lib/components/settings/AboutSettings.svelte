<script lang="ts" module>
	import { invoke } from '@tauri-apps/api/core';
	type Check =
		| { status: 'current' | 'unpublished' }
		| { status: 'available'; version: string; digest: string; size: number };
	// Settings can close while the system authentication dialog has focus.
	let phase = $state<'idle' | 'checking' | 'available' | 'installing' | 'installed' | 'restarting'>(
		'idle'
	);
	let offer = $state<Extract<Check, { status: 'available' }>>();
	let message = $state('Check GitHub for stable Ubuntu releases.');
	let failed = $state(false);
	async function check() {
		phase = 'checking';
		failed = false;
		message = 'Checking GitHub…';
		try {
			const result = await invoke<Check>('check_github_release');
			if (result.status === 'available') {
				offer = result;
				phase = 'available';
				message = `Version ${result.version} is available (${Math.ceil(result.size / 1048576)} MB). Ubuntu will ask for administrator approval.`;
				return;
			}
			message =
				result.status === 'current'
					? 'FlareUp is up to date.'
					: 'No stable release has been published yet.';
		} catch (e) {
			failed = true;
			message = String(e);
		}
		phase = 'idle';
	}
	async function install() {
		if (phase !== 'available' || !offer) return;
		phase = 'installing';
		message = 'Downloading and verifying the package. Approve the Ubuntu prompt to install.';
		try {
			await invoke('install_github_release', { version: offer.version, digest: offer.digest });
			phase = 'installed';
			message = `Version ${offer.version} installed. Restart FlareUp to use it.`;
		} catch (e) {
			failed = true;
			message = String(e);
			phase = 'idle';
		}
	}
	async function restart() {
		phase = 'restarting';
		try {
			await invoke('restart_after_update');
		} catch {
			phase = 'installed';
			message = 'Quit FlareUp from the tray and reopen it to finish updating.';
		}
	}
</script>

<script lang="ts">
	import { APP_VERSION } from '$lib/version';
	import { Button } from '$lib/components/ui/button';
	import icon from '../../../../src-tauri/icons/128x128.png';
</script>

<div class="flex h-full flex-col items-center justify-center gap-2 p-6 text-center">
	<img src={icon} alt="" width="76" height="76" class="mb-1" />
	<h3 class="text-xl font-semibold tracking-tight">FlareUp</h3>
	<p class="text-muted-foreground text-sm">Version {APP_VERSION}</p>
	<p role="status" class="mt-2 max-w-md text-sm" class:text-destructive={failed}>{message}</p>
	<div class="mt-2 flex gap-2">
		{#if phase === 'available'}
			<Button
				variant="outline"
				onclick={() => {
					phase = 'idle';
					message = 'Update postponed.';
				}}>Later</Button
			>
			<Button onclick={install}>Install {offer?.version}</Button>
		{:else if phase === 'installed' || phase === 'restarting'}
			<Button disabled={phase === 'restarting'} onclick={restart}>Restart FlareUp</Button>
		{:else}
			<Button onclick={check} disabled={phase !== 'idle'}
				>{phase === 'checking'
					? 'Checking…'
					: phase === 'installing'
						? 'Installing…'
						: 'Check for Updates'}</Button
			>
		{/if}
	</div>
</div>
