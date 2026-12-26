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
export function focusPrimary(input: HTMLInputElement) {
	let disposed = false;

	async function focus(opening = false) {
		const previous = document.activeElement;
		if (!opening || !input.isConnected) await tick();
		if (disposed || !input.isConnected || input.disabled || document.hidden) return;
		if (focusManager.activeScope !== 'main-input' || input.closest('[inert]')) return;

		const dialog = document.querySelector('dialog[open], [role="dialog"][aria-modal="true"]');
		if (dialog && !dialog.contains(input)) return;

		const active = document.activeElement;
		if (active === input) return;
		// Do not override a click during navigation, a user's Tab choice or a
		// secondary editor when the desktop gives the window focus again.
		if (active && active !== document.body && (!opening || active !== previous)) return;
		input.focus({ preventScroll: true });
	}

	function recover() {
		void focus();
	}

	void focus(true);
	window.addEventListener('focus', recover);
	document.addEventListener('visibilitychange', recover);
	return {
		destroy() {
			disposed = true;
			window.removeEventListener('focus', recover);
			document.removeEventListener('visibilitychange', recover);
		}
	};
}
