import { tick, untrack } from 'svelte';

class FocusManager {
	#stack = $state<string[]>(['main-input']);

	get activeScope(): string | undefined {
		return this.#stack.at(-1);
	}

	requestFocus(scopeId: string) {
		if (this.activeScope !== scopeId) {
			this.#stack.push(scopeId);
			this.#stack = [...this.#stack];
		}
	}

	releaseFocus(scopeId: string) {
		if (this.activeScope === scopeId) {
			this.#stack.pop();
			this.#stack = [...this.#stack];
		} else {
			// If not active, remove it from wherever it is.
			// This handles cases where a scope is closed out of order.
			const index = this.#stack.lastIndexOf(scopeId);
			if (index > -1) {
				this.#stack.splice(index, 1);
				this.#stack = [...this.#stack];
			}
		}
	}

	// Each overlay owns its scope until it closes or its view is destroyed.
	// Do not subscribe an overlay's effect to changes made by other overlays.
	trackScope(scopeId: string, open: boolean) {
		if (!open) return;
		untrack(() => this.requestFocus(scopeId));
		return () => this.releaseFocus(scopeId);
	}

	reset() {
		this.#stack = ['main-input'];
	}
}

export const focusManager = new FocusManager();

/** Give the newly mounted view its typing target, then recover only lost focus. */
export function focusPrimary(input: HTMLInputElement, recoverOnBlur = false) {
	let disposed = false;
	let pendingActivation = false;

	async function focus(opening = false) {
		const previous = document.activeElement;
		if (!opening || !input.isConnected) await tick();
		if (disposed || !input.isConnected || input.disabled || document.hidden) return;
		const reopening = pendingActivation;
		pendingActivation = false;
		if (focusManager.activeScope !== 'main-input' || input.closest('[inert]')) return;

		const dialog = document.querySelector('dialog[open], [role="dialog"][aria-modal="true"]');
		if (dialog && !dialog.contains(input)) return;

		const active = document.activeElement;
		if (active === input) return;
		// An explicit reopen can leave a stale button selected. Ordinary focus
		// changes must preserve Tab navigation, dialogs and secondary editors.
		if (active && active !== document.body) {
			if (active !== previous) return;
			if (!opening && (!reopening || !active.matches('button, [role="button"]'))) return;
		}
		input.focus({ preventScroll: true });
	}

	function recover() {
		void focus();
	}

	// A view change can leave focus on the document without a window
	// activation event. Let the next control receive focus before checking.
	let frame: number | undefined;
	function cancelRecovery() {
		if (frame !== undefined) cancelAnimationFrame(frame);
		frame = undefined;
	}
	function afterLayout() {
		cancelRecovery();
		frame = requestAnimationFrame(recover);
	}

	function activate() {
		pendingActivation = true;
		recover();
		afterLayout();
	}

	void focus(true);
	window.addEventListener('flareup:activate', activate);
	if (recoverOnBlur) {
		afterLayout();
		input.addEventListener('blur', afterLayout);
		window.addEventListener('blur', cancelRecovery);
	}
	window.addEventListener('focus', recover);
	document.addEventListener('visibilitychange', recover);
	return {
		destroy() {
			disposed = true;
			cancelRecovery();
			input.removeEventListener('blur', afterLayout);
			window.removeEventListener('blur', cancelRecovery);
			window.removeEventListener('flareup:activate', activate);
			window.removeEventListener('focus', recover);
			document.removeEventListener('visibilitychange', recover);
		}
	};
}
