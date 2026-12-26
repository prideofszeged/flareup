<script lang="ts">
	import { settingsStore } from '$lib/settings.svelte';
	import SettingSection from './SettingSection.svelte';
	import SettingItem from './SettingItem.svelte';
	import { Checkbox } from '$lib/components/ui/checkbox';
	import { Input } from '$lib/components/ui/input';
	import LocalCommandSettings from './LocalCommandSettings.svelte';

	const { settings } = $derived(settingsStore);
	let policyError = $state('');
	async function changePolicy(
		key:
			| 'localCommandsEnabled'
			| 'automationEngineEnabled'
			| 'automationEnableScheduleTriggers'
			| 'automationEnableTypedTriggers',
		enabled: boolean
	) {
		policyError = '';
		try {
			await settingsStore.updateSetting(key, enabled);
		} catch (error) {
			policyError = String(error);
		}
	}

	function updateIntSetting(
		key:
			| 'automationDefaultShellTimeoutMs'
			| 'automationMaxShellTimeoutMs'
			| 'automationRunLogRetentionDays',
		value: number,
		min: number,
		max: number
	) {
		if (Number.isNaN(value)) return;
		settingsStore.updateSetting(key, Math.min(max, Math.max(min, value)));
	}
</script>

<div class="h-full overflow-y-auto px-6 py-4">
	<h2 class="mb-6 text-lg font-semibold">Automation Settings</h2>

	{#if policyError}<p role="alert" class="text-destructive mb-3 text-sm">{policyError}</p>{/if}
	<SettingSection title="Engine" description="Core automation runtime switches">
		<SettingItem
			label="Enable Automation Engine"
			description="Disable all automation runs when off"
		>
			{#snippet control()}
				<Checkbox
					checked={settings.automationEngineEnabled}
					onCheckedChange={(checked) => changePolicy('automationEngineEnabled', checked === true)}
				/>
			{/snippet}
		</SettingItem>
		<SettingItem label="Enable Schedule Triggers">
			{#snippet control()}
				<Checkbox
					checked={settings.automationEnableScheduleTriggers}
					onCheckedChange={(checked) =>
						changePolicy('automationEnableScheduleTriggers', checked === true)}
				/>
			{/snippet}
		</SettingItem>
		<SettingItem label="Enable Typed Triggers">
			{#snippet control()}
				<Checkbox
					checked={settings.automationEnableTypedTriggers}
					onCheckedChange={(checked) =>
						changePolicy('automationEnableTypedTriggers', checked === true)}
				/>
			{/snippet}
		</SettingItem>
		<SettingItem label="Enable Local Webhooks" description="Reserved for future trigger support">
			{#snippet control()}
				<Checkbox
					checked={settings.automationEnableLocalWebhooks}
					onCheckedChange={(checked) =>
						settingsStore.updateSetting('automationEnableLocalWebhooks', checked === true)}
				/>
			{/snippet}
		</SettingItem>
	</SettingSection>

	<SettingSection
		title="Local Commands"
		description="Approve specific desktop actions for local integrations"
	>
		<SettingItem
			label="Enable local commands"
			description="Allow approved apps and workflows to be started by local integrations"
		>
			{#snippet control()}
				<Checkbox
					checked={settings.localCommandsEnabled}
					onCheckedChange={(checked) => changePolicy('localCommandsEnabled', checked === true)}
				/>
			{/snippet}
		</SettingItem>
		<LocalCommandSettings />
	</SettingSection>

	<SettingSection title="Safety Defaults" description="Default behavior for risky actions">
		<SettingItem label="Confirm Shell Actions by Default">
			{#snippet control()}
				<Checkbox
					checked={settings.automationConfirmShellByDefault}
					onCheckedChange={(checked) =>
						settingsStore.updateSetting('automationConfirmShellByDefault', checked === true)}
				/>
			{/snippet}
		</SettingItem>
		<SettingItem label="Confirm Process Actions by Default">
			{#snippet control()}
				<Checkbox
					checked={settings.automationConfirmProcessByDefault}
					onCheckedChange={(checked) =>
						settingsStore.updateSetting('automationConfirmProcessByDefault', checked === true)}
				/>
			{/snippet}
		</SettingItem>
	</SettingSection>

	<SettingSection title="Timeouts And Logs" description="Runtime limits and retention">
		<SettingItem label="Default Shell Timeout (ms)">
			{#snippet control()}
				<Input
					type="number"
					min="1"
					max="600000"
					value={settings.automationDefaultShellTimeoutMs}
					onchange={(e) =>
						updateIntSetting(
							'automationDefaultShellTimeoutMs',
							parseInt((e.target as HTMLInputElement).value),
							1,
							600000
						)}
					class="w-28"
				/>
			{/snippet}
		</SettingItem>
		<SettingItem label="Maximum Shell Timeout (ms)">
			{#snippet control()}
				<Input
					type="number"
					min="1000"
					max="600000"
					value={settings.automationMaxShellTimeoutMs}
					onchange={(e) =>
						updateIntSetting(
							'automationMaxShellTimeoutMs',
							parseInt((e.target as HTMLInputElement).value),
							1000,
							600000
						)}
					class="w-28"
				/>
			{/snippet}
		</SettingItem>
		<SettingItem label="Run Log Retention (days)">
			{#snippet control()}
				<Input
					type="number"
					min="1"
					max="3650"
					value={settings.automationRunLogRetentionDays}
					onchange={(e) =>
						updateIntSetting(
							'automationRunLogRetentionDays',
							parseInt((e.target as HTMLInputElement).value),
							1,
							3650
						)}
					class="w-24"
				/>
			{/snippet}
		</SettingItem>
	</SettingSection>
</div>
