<script lang="ts">
	import { onDestroy, onMount } from 'svelte';
	import { invoke } from '@tauri-apps/api/core';
	import { writeText } from '@tauri-apps/plugin-clipboard-manager';
	import { settingsStore } from '$lib/settings.svelte';
	import { Button } from '$lib/components/ui/button';
	import { Input } from '$lib/components/ui/input';

	type LocalCommand = {
		id: string;
		name: string;
		kind: 'application' | 'workflow';
		revision: string;
	};

	let commands = $state<LocalCommand[]>([]);
	let query = $state('');
	let loading = $state(false);
	let error = $state('');
	let copiedId = $state('');
	let requestId = 0;

	const visibleCommands = $derived.by(() => {
		const term = query.trim().toLocaleLowerCase();
		return commands.filter((command) =>
			`${command.name} ${command.id} ${command.kind}`.toLocaleLowerCase().includes(term)
		);
	});
	const staleApprovals = $derived(
		Object.entries(settingsStore.settings.localCommandApprovals).filter(([id, revision]) => {
			const current = commands.find((command) => command.id === id);
			return !current || current.revision !== revision;
		})
	);

	async function refresh() {
		const currentRequest = ++requestId;
		loading = true;
		error = '';
		try {
			const result = await invoke<LocalCommand[]>('local_command_catalog');
			if (currentRequest === requestId) commands = result ?? [];
		} catch (cause) {
			if (currentRequest === requestId) error = String(cause);
		} finally {
			if (currentRequest === requestId) loading = false;
		}
	}

	async function setApproval(id: string, revision: string | null) {
		const approvals = { ...settingsStore.settings.localCommandApprovals };
		if (revision === null) delete approvals[id];
		else approvals[id] = revision;
		error = '';
		try {
			await settingsStore.updateSetting('localCommandApprovals', approvals);
		} catch (cause) {
			error = `Could not save command approval: ${String(cause)}`;
		}
	}

	async function copyId(id: string) {
		try {
			await writeText(id);
			copiedId = id;
		} catch (cause) {
			error = `Could not copy command ID: ${String(cause)}`;
		}
	}

	onMount(() => void refresh());
	onDestroy(() => {
		requestId++;
	});
</script>

<div class="space-y-3">
	<p class="text-muted-foreground text-xs">
		While Flare is running, any app under your Linux account, including VoiceDesk, can run approved
		commands. Changes to a desktop entry or workflow require approval again. Eligible workflows must
		be enabled and trusted and can only show a fixed message, wait, or open a desktop app.
	</p>
	<div class="flex gap-2">
		<Input aria-label="Search local commands" bind:value={query} placeholder="Search commands" />
		<Button variant="outline" onclick={refresh} disabled={loading}>
			{loading ? 'Loading…' : 'Refresh'}
		</Button>
	</div>
	{#if error}<p role="alert" class="text-destructive text-sm">{error}</p>{/if}
	{#if commands.length === 0 && !loading && !error}
		<p class="text-muted-foreground text-sm">No local commands are available.</p>
	{/if}
	<ul class="space-y-2">
		{#each visibleCommands as command (command.id)}
			{@const approved =
				settingsStore.settings.localCommandApprovals[command.id] === command.revision}
			<li class="flex items-center gap-3 rounded-md border p-3">
				<div class="min-w-0 flex-1">
					<div class="truncate text-sm font-medium">{command.name}</div>
					<div class="text-muted-foreground text-xs">{command.kind} · {command.id}</div>
				</div>
				<Button
					variant="ghost"
					size="sm"
					aria-label={`Copy ID for ${command.name}`}
					onclick={() => copyId(command.id)}
				>
					{copiedId === command.id ? 'Copied' : 'Copy ID'}
				</Button>
				<Button
					variant={approved ? 'outline' : 'default'}
					size="sm"
					aria-label={`${approved ? 'Revoke' : 'Approve'} ${command.name}`}
					onclick={() => setApproval(command.id, approved ? null : command.revision)}
				>
					{approved ? 'Revoke' : 'Approve'}
				</Button>
			</li>
		{/each}
	</ul>
	{#if commands.length > 0 && visibleCommands.length === 0}
		<p class="text-muted-foreground text-sm">No commands match this search.</p>
	{/if}
	{#if !loading && !error && staleApprovals.length > 0}
		<div class="border-t pt-3">
			<h4 class="mb-2 text-sm font-medium">Stale approvals</h4>
			<p class="text-muted-foreground mb-2 text-xs">
				These saved approvals no longer match the current command revision or catalog. Revoke each
				one or approve the current revision above.
			</p>
			{#each staleApprovals as [id] (id)}
				<div class="flex items-center justify-between gap-3 py-1">
					<code class="truncate text-xs">{id}</code>
					<Button
						variant="outline"
						size="sm"
						aria-label={`Revoke ${id}`}
						onclick={() => setApproval(id, null)}>Revoke</Button
					>
				</div>
			{/each}
		</div>
	{/if}
</div>
