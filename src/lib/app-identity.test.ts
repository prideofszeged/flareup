import { describe, expect, it } from 'vitest';
import { appLabel, legacyAppIds, resolveAppId, type App } from './app-identity';

const firefox: App = {
	id: 'desktop:firefox_firefox.desktop',
	desktop_file: '/var/lib/snapd/desktop/applications/firefox_firefox.desktop',
	name: 'Firefox',
	source: 'Snap',
	exec: '/snap/bin/firefox %u'
};

describe('desktop identities', () => {
	it('resolves old executable keys and keeps missing applications recoverable', () => {
		const ids = legacyAppIds([firefox]);
		expect(resolveAppId(firefox.exec, ids)).toBe(firefox.id);
		expect(resolveAppId(firefox.id, ids)).toBe(firefox.id);
		expect(resolveAppId('missing-app %U', ids)).toBe('missing-app %U');
	});

	it('never selects among multiple desktop IDs sharing an executable', () => {
		const second = { ...firefox, id: 'desktop:other.desktop' };
		const ids = legacyAppIds([firefox, second]);
		expect(ids.has(firefox.exec)).toBe(false);
		expect(appLabel(second)).not.toBe(appLabel(firefox));
	});
});
