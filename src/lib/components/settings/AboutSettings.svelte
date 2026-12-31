<script lang="ts">
	import { APP_VERSION } from '$lib/version';
	import icon from '../../../../src-tauri/icons/128x128.png';
</script>

<div class="flex h-full flex-col items-center justify-center gap-2 p-8 text-center">
	<img src={icon} alt="" width="88" height="88" class="mb-2" />
	<h3 class="text-xl font-semibold tracking-tight">FlareUp</h3>
	<p class="text-muted-foreground text-sm">Version {APP_VERSION}</p>
	<p class="text-muted-foreground mt-3 text-sm">Launch apps, run commands and automate tasks.</p>
</div>
