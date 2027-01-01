const { test, after } = require('node:test');
const assert = require('node:assert/strict');
const { spawn } = require('node:child_process');
const { mkdtempSync, writeFileSync, readFileSync, rmSync, mkdirSync, cpSync } = require('node:fs');
const { tmpdir } = require('node:os');
const { join, resolve } = require('node:path');
const { buildSync } = require('esbuild');
const { Unpackr } = require('msgpackr');
const { inflateSync } = require('node:zlib');
const { setTimeout: delay } = require('node:timers/promises');

const dir = mkdtempSync(join(tmpdir(), 'flareup-compat-'));
after(() => rmSync(dir, { recursive: true, force: true }));
function bundle(name) {
	const outfile = join(dir, name + '.cjs');
	buildSync({
		entryPoints: [resolve(__dirname, '../src/' + name + '.ts')],
		platform: 'node',
		bundle: true,
		outfile
	});
	return outfile;
}
const host = bundle('index');
const { sshArgs, storeBridge } = require(bundle('store-bridges'));
test('SSH keeps identity paths atomic and rejects unsafe targets and ports', () => {
	assert.deepEqual(sshArgs({ address: '::1', sshKey: '/tmp/my key', port: '2222' }), [
		'-p',
		'2222',
		'-i',
		'/tmp/my key',
		'--',
		'::1'
	]);
	assert.deepEqual(sshArgs({ name: 'work', config: { file: '/tmp/config file' } }), [
		'-F',
		'/tmp/config file',
		'--',
		'work'
	]);
	assert.deepEqual(sshArgs({ name: 'work', address: 'other' }, true), ['--', 'work']);
	for (const change of [
		{ address: '-oProxyCommand=x' },
		{ address: 'a;ls' },
		{ user: '-o' },
		{ port: '65536' },
		{ port: '0' },
		{ command: 'echo hello' }
	])
		assert.throws(() => sshArgs({ address: 'test.invalid', ...change }));
	assert.equal(storeBridge('ssh-manager', 'show', 'unknown build'), undefined);
});

const { mapCommand, sleepRequest } = require(bundle('linux'));
const { inspectExtension } = require(bundle('diagnostics'));
const fixtures = process.env.FLAREUP_STORE_FIXTURES;
const data = join(dir, 'data');
const plugins = join(data, 'plugins');
mkdirSync(plugins, { recursive: true });
writeFileSync(
	join(data, 'preferences.json'),
	JSON.stringify({ translate: { lang1: 'el', lang2: 'en', autoInput: false } })
);
const options = ['--data-dir=' + data, '--cache-dir=' + join(dir, 'cache')];

function session(t, binary = host, replies) {
	const child = spawn(process.execPath, [binary, ...options], {
		cwd: dir,
		env: {
			...(replies ? { PATH: dir, TMPDIR: dir, LANG: 'C.UTF-8' } : process.env),
			HOME: dir,
			XDG_DATA_HOME: data,
			DBUS_SESSION_BUS_ADDRESS: 'unix:path=' + join(dir, 'no-live-bus'),
			XDG_RUNTIME_DIR: dir
		}
	});
	t.after(() => child.kill());
	let buf = Buffer.alloc(0),
		err = '';
	const messages = [],
		decoder = new Unpackr();
	child.stderr.on('data', (b) => (err += b));
	child.stdout.on('data', (b) => {
		buf = Buffer.concat([buf, b]);
		while (buf.length >= 4) {
			const header = buf.readUInt32BE(),
				size = header & 0x7fffffff;
			if (buf.length < 4 + size) return;
			const bytes = buf.subarray(4, 4 + size);
			buf = buf.subarray(4 + size);
			const m = decoder.unpack(header >>> 31 ? inflateSync(bytes) : bytes);
			if (replies && m.type === 'invoke_command') {
				const { requestId, command } = m.payload;
				send('invoke_command-response', { requestId, result: replies[command] });
			}
			if (m.type === 'BATCH_UPDATE') messages.push(...m.payload);
			else messages.push(m);
		}
	});
	function send(action, payload) {
		child.stdin.write(JSON.stringify({ action, payload }) + '\n');
	}
	return {
		launch(extension, name, mode = 'view') {
			send('run-plugin', { pluginPath: join(plugins, extension, name + '.js'), mode });
		},
		fire(instanceId, handlerName, ...args) {
			send('dispatch-event', { instanceId, handlerName, args });
		},
		async wait(predicate) {
			for (let i = 0; i < 240; i++) {
				const m = messages.find(predicate);
				if (m) return m.payload;
				if (child.exitCode !== null) break;
				await delay(50);
			}
			assert.fail(JSON.stringify(messages.slice(-5)) + err.slice(-500));
		},
		messages,
		close() {
			child.kill();
		}
	};
}
test('maps argument vectors without parsing shell commands', () => {
	assert.deepEqual(mapCommand('/usr/bin/pbpaste', [], true), ['wl-paste', ['--no-newline']]);
	assert.deepEqual(mapCommand('pbcopy', [], false), ['xclip', ['-selection', 'clipboard', '-in']]);
	assert.deepEqual(mapCommand('/usr/bin/open', [['a file; other']]), [
		'xdg-open',
		['a file; other']
	]);
	assert.throws(() => mapCommand('open', [['-a', 'Safari']]));
	assert.deepEqual(mapCommand('/bin/sh', [['-c', 'echo ok']]), ['/bin/sh', ['-c', 'echo ok']]);
	assert.deepEqual(sleepRequest(['-u', '-dmi', '-t', '20']), ['12', '20', '0']);
	for (const args of [['-t', 'oops'], ['-s'], ['-w', '0'], ['-m'], ['sh']])
		assert.throws(() => sleepRequest(args));
});
test('missing modules do not kill the host and React owns nested action hooks', async (t) => {
	const d = join(plugins, 'sample');
	mkdirSync(d);
	const dep = join(d, 'node_modules', 'example');
	mkdirSync(dep, { recursive: true });
	writeFileSync(join(dep, 'package.json'), JSON.stringify({ exports: { './lite': './lite.js' } }));
	writeFileSync(join(dep, 'lite.js'), "module.exports = 'Nested action'");
	writeFileSync(
		join(d, 'package.json'),
		JSON.stringify({ name: 'sample', commands: [{ name: 'bad', mode: 'view' }] })
	);
	writeFileSync(join(d, 'bad.js'), "require('not-installed-here')");
	assert.match(inspectExtension(d)[0].warnings[0], /not-installed-here/);
	writeFileSync(
		join(d, 'good.js'),
		`
 const {List,Action,ActionPanel}=require('@raycast/api');
 const h=React.createElement;
 function Actions(){const label=React.useMemo(()=>require('example/lite'),[]);return h(ActionPanel,null,h(Action,{title:label}));}
 module.exports.default=()=>h(List,{actions:h(Actions)});
 `
	);
	const s = session(t);
	s.launch('sample', 'bad');
	await s.wait((m) => m.type === 'SHOW_HUD' && m.payload.title.includes('not-installed-here'));
	s.launch('sample', 'good');
	await s.wait((m) => m.payload?.props?.title === 'Nested action');
	await s.wait((m) => m.payload?.namedChildren?.actions);
});
test('unavailable session manager reports failure and does not announce success', async (t) => {
	const d = join(plugins, 'fail-closed');
	mkdirSync(d);
	writeFileSync(
		join(d, 'test.js'),
		`
 module.exports.default=async()=>new Promise((resolve,reject)=>{
 const proc=require('node:child_process').spawn('/usr/bin/caffeinate',['-i','-t','1']);
 proc.once('error',reject);proc.once('spawn',resolve);
 });
 `
	);
	const s = session(t);
	s.launch('fail-closed', 'test', 'no-view');
	await s.wait((m) => m.type === 'SHOW_HUD' && m.payload.title.includes('Could not inhibit sleep'));
	assert.ok(!s.messages.some((m) => m.payload === 'No-view command finished.'));
});
if (fixtures) {
	for (const slug of [
		'translate',
		'coffee',
		'qrcode-generator',
		'color-picker',
		'ssh-manager',
		'devutils',
		'spotify-player'
	])
		cpSync(join(fixtures, slug), join(plugins, slug), { recursive: true });
}
test(
	'Store Translate loads its dependencies, translates and offers the right copy action',
	{ skip: !fixtures },
	async (t) => {
		const report = inspectExtension(join(plugins, 'translate')).find((c) => c.name === 'translate');
		assert.ok(report.dependencies.includes('dequal/lite'));
		// Optional speech playback calls afplay. Text translation still works.
		assert.deepEqual(report.warnings, ['May require unsupported macOS tool: afplay']);
		const s = session(t);
		s.launch('translate', 'translate');
		const root = await s.wait((m) => m.type === 'CREATE_INSTANCE' && m.payload.type === 'List');
		s.fire(root.id, 'onSearchTextChange', 'Good morning');
		await s.wait((m) => m.payload?.props?.title === 'Καλημέρα');
		const copies = s.messages
			.filter((m) => m.payload?.type === 'Action.CopyToClipboard')
			.map((m) => m.payload.id);
		await s.wait((m) => copies.includes(m.payload?.id) && m.payload?.props?.content === 'Καλημέρα');
		s.fire(root.id, 'onSearchTextChange', 'Καλημέρα');
		await s.wait((m) => m.payload?.props?.title === 'Good morning');
	}
);
test(
	'Store Coffee renders a date/time picker and manages an inhibitor across host restarts',
	{ skip: !fixtures },
	async (t) => {
		// Replace only the bus boundary. Leave the Store archive, helper process,
		// acknowledgement, PID checks, session persistence and signalling intact.
		const mock = join(dir, 'mock.cjs');
		writeFileSync(
			mock,
			readFileSync(host, 'utf8').replace(
				'from gi.repository import Gio, GLib',
				readFileSync(join(__dirname, 'session.py'), 'utf8')
			)
		);
		async function run(name) {
			const h = session(t, mock);
			h.launch('coffee', name, 'no-view');
			await h.wait((m) => m.payload === 'No-view command finished.');
			h.close();
			return h.messages.find((m) => m.type === 'SHOW_HUD').payload.title;
		}
		const s = session(t, mock);
		s.launch('coffee', 'caffeinateUntil');
		const field = await s.wait((m) => m.payload?.props?.inputType === 'datetime-local');
		const submit = await s.wait((m) => m.payload?.type === 'Action.SubmitForm');
		s.fire(submit.id, 'onSubmit', { target: { localDate: field.props.defaultValue } });
		await s.wait((m) => m.type === 'SHOW_HUD' && m.payload.title.includes('until'));
		s.close();
		assert.match(await run('decaffeinate'), /stopped/);
		assert.match(await run('caffeinate'), /now caffeinated/);
		const [pid, flags] = readFileSync(join(dir, 'inhibitions'), 'utf8')
			.trim()
			.split('\n')
			.at(-1)
			.split(' ')
			.map(Number);
		assert.equal(flags, 12);
		process.kill(pid, 0);
		assert.match(await run('decaffeinate'), /stopped/);
		for (let n = 0; n < 40; n++) {
			try {
				if (readFileSync('/proc/' + pid + '/cmdline').length === 0) return;
			} catch (e) {
				if (e.code === 'ENOENT') return;
				throw e;
			}
			await delay(50);
		}
		assert.fail('Coffee helper still running');
	}
);

test(
	'Store QR Code Generator makes PNGs from form, clipboard and selection',
	{ skip: !fixtures },
	async (t) => {
		for (const cmd of ['index', 'clipboard', 'selection']) {
			const s = session(t, host, {
				clipboard_read_text: { text: 'FlareUp demo' },
				get_selected_text: 'FlareUp demo'
			});
			s.launch('qrcode-generator', cmd);
			if (cmd === 'index') {
				const submit = await s.wait((m) => m.payload?.props?.title === 'Generate and Show');
				assert.ok(s.messages.some((m) => m.payload?.type === 'Form.Checkbox'));
				assert.ok(s.messages.some((m) => m.payload?.type === 'Form.Separator'));
				s.fire(submit.id, 'onSubmit', {
					url: 'FlareUp demo',
					format: 'png-bg',
					color: 'custom',
					customColor: '#000000',
					shorten: false,
					utmEnabled: false
				});
			}
			const detail = await s.wait((m) =>
				m.payload?.props?.markdown?.includes('data:image/png;base64,')
			);
			const bytes = Buffer.from(
				detail.props.markdown.match(/base64,([A-Za-z0-9+/=]+)/)[1],
				'base64'
			);
			assert.equal(bytes.subarray(0, 8).toString('hex'), '89504e470d0a1a0a');
			assert.equal(bytes.readUInt32BE(16), 512);
			assert.equal(bytes.readUInt32BE(20), 512);
			s.close();
		}
	}
);

test(
	'Store Color Picker converts selected red and detects the Linux picker',
	{ skip: !fixtures },
	async (t) => {
		const s = session(t, host, { get_selected_text: '#ff0000' });
		s.launch('color-picker', 'convert-color');
		await s.wait(
			(m) => m.payload?.props?.title === 'RGB' && m.payload.props.subtitle === 'rgb(255, 0, 0)'
		);
		const commands = inspectExtension(join(plugins, 'color-picker'));
		assert.match(
			commands.find((c) => c.name === 'pick-color').adapters.join(' '),
			/desktop portal/
		);
	}
);

test(
	'Store SSH Manager saves and reloads a dummy connection and opens it in a test terminal',
	{ skip: !fixtures },
	async (t) => {
		const create = session(t, host, {});
		create.launch('ssh-manager', 'create');
		const save = await create.wait((m) => m.payload?.props?.title === 'Save');
		create.fire(save.id, 'onSubmit', {
			name: 'Fixture',
			address: 'host.invalid',
			user: 'test',
			port: '22'
		});
		await create.wait(
			(m) => m.type === 'SHOW_HUD' && m.payload.title === 'Connection Fixture Saved'
		);
		create.close();
		const show = session(t, host, {});
		show.launch('ssh-manager', 'show');
		await show.wait((m) => m.payload?.props?.content === 'ssh test@host.invalid -p 22');
		assert.ok(
			inspectExtension(join(plugins, 'ssh-manager'))
				.find((c) => c.name === 'show')
				.adapters.some((w) => w.includes('OpenSSH'))
		);
		// The child has no system tools in PATH and receives no live desktop RPCs.
		const open = await show.wait((m) => m.payload?.props?.title === 'Open Connection');
		show.fire(open.id, 'onAction');
		await show.wait(
			(m) => m.type === 'SHOW_TOAST' && m.payload.message?.includes('x-terminal-emulator')
		);
		const log = join(dir, 'terminal.args');
		writeFileSync(
			join(dir, 'x-terminal-emulator'),
			`#!/bin/sh
printf '%s\\n' "$@" > "$HOME/terminal.args"
`,
			{ mode: 0o755 }
		);
		show.fire(open.id, 'onAction');
		for (let i = 0; i < 100 && !require('node:fs').existsSync(log); i++) await delay(25);
		assert.deepEqual(readFileSync(log, 'utf8').trim().split('\n'), [
			'-e',
			'/usr/bin/ssh',
			'-p',
			'22',
			'--',
			'test@host.invalid'
		]);
	}
);

test(
	'Store DevUtils requests a companion app for each command when absent',
	{ skip: !fixtures },
	async (t) => {
		const commands = inspectExtension(join(plugins, 'devutils'));
		assert.equal(commands.length, 41);
		const s = session(t, host, { get_applications: [] });
		for (const c of commands) {
			assert.ok(c.warnings.some((w) => w.includes('desktop application')));
			s.messages.length = 0;
			s.launch('devutils', c.name, c.mode);
			await s.wait((m) => m.payload === 'No-view command finished.');
			assert.ok(
				s.messages.some(
					(m) => m.type === 'SHOW_TOAST' && m.payload.title === 'DevUtils is not installed'
				),
				c.name
			);
			assert.ok(!s.messages.some((m) => m.type === 'open'));
		}
	}
);

test(
	'Store Pick Color formats portal RGB and leaves clipboard alone on cancellation or error',
	{ skip: !fixtures },
	async (t) => {
		for (const status of [0, 1, 2]) {
			const mock = join(dir, 'pick' + status + '.cjs');
			writeFileSync(
				mock,
				readFileSync(host, 'utf8').replace(
					'def portal():',
					() =>
						readFileSync(join(__dirname, 'picker.py'), 'utf8').replace('STATUS', String(status)) +
						'\ndef portal():'
				)
			);
			const s = session(t, mock, {});
			if (status === 0) {
				const wheel = session(t, mock, {});
				wheel.launch('color-picker', 'color-wheel');
				const png = readFileSync(
					join(plugins, 'color-picker/assets/rgb-color-wheel.png'),
					'base64'
				);
				await wheel.wait(
					(m) =>
						m.payload?.props?.markdown === '![RGB Color Wheel](data:image/png;base64,' + png + ')'
				);
				await wheel.wait(
					(m) =>
						m.payload?.command === 'clipboard_copy' && m.payload.params.content.text === '#FF8000'
				);
				await wheel.wait((m) => m.type === 'close-main-window');
				wheel.close();
			}
			s.launch('color-picker', 'pick-color', 'no-view');
			await s.wait((m) => m.payload === 'No-view command finished.');
			const copies = s.messages
				.filter((m) => m.payload?.command === 'clipboard_copy')
				.map((m) => m.payload.params.content.text);
			assert.deepEqual(
				copies,
				status === 0 ? ['#FF8000'] : [],
				JSON.stringify(s.messages).slice(-1100)
			);
			assert.equal(
				s.messages.some((m) => m.type === 'SHOW_HUD' && m.payload.title.includes('Failed picking')),
				status === 2
			);
			s.close();
		}
	}
);

test(
	'Store Spotify Player controls only Spotify and renders Now Playing',
	{ skip: !fixtures },
	async (t) => {
		const slug = 'spotify-player';
		const mock = join(dir, 'spotify.cjs');
		const marker = 'def call(interface, method, args=None):';
		writeFileSync(
			mock,
			readFileSync(host, 'utf8').replace(
				marker,
				() => readFileSync(join(__dirname, 'spotify.py'), 'utf8') + '\n' + marker
			)
		);
		const controls = {
			togglePlayPause: ['PlayPause'],
			next: ['Next'],
			previous: ['Previous'],
			volume0: ['Set', 'Volume', 0],
			volume25: ['Set', 'Volume', 0.25],
			volume50: ['Set', 'Volume', 0.5],
			volume75: ['Set', 'Volume', 0.75],
			volume100: ['Set', 'Volume', 1],
			volumeUp: ['Set', 'Volume', 1],
			volumeDown: ['Set', 'Volume', 0.85],
			toggleShuffle: ['Set', 'Shuffle', true],
			cycleRepeat: ['Set', 'LoopStatus', 'Track'],
			skip15: ['Seek', 15000000],
			back15: ['Seek', -15000000],
			replay: ['Seek', -7300000]
		};
		const metadata = {
			'current-track': null,
			copyArtistAndTitle: 'Fixture · One, Two',
			copyUrl: 'https://open.spotify.com/track/Test42',
			copyEmbed: /src="https:\/\/open.spotify.com\/embed\/track\/Test42"/
		};
		const commands = inspectExtension(join(plugins, slug));
		assert.deepEqual(
			commands
				.filter((c) => c.adapters.some((a) => a.includes('MPRIS')))
				.map((c) => c.name)
				.sort(),
			[...Object.keys(controls), ...Object.keys(metadata), 'nowPlaying'].sort()
		);
		assert.equal(storeBridge(slug, 'next', 'updated bundle'), undefined);
		const s = session(t, mock, {});
		for (const name of [...Object.keys(controls), ...Object.keys(metadata)]) {
			s.messages.length = 0;
			s.launch(slug, name, 'no-view');
			await s.wait((m) => m.payload === 'No-view command finished.');
			const copies = s.messages
				.filter((m) => m.payload?.command === 'clipboard_copy')
				.map((m) => m.payload.params.content.text);
			if (name === 'copyEmbed') assert.match(copies[0], metadata[name]);
			else assert.deepEqual(copies, metadata[name] ? [metadata[name]] : []);
			if (name === 'current-track')
				assert.ok(
					s.messages.some((m) => m.type === 'SHOW_HUD' && m.payload.title === 'Fixture · One, Two')
				);
		}
		s.messages.length = 0;
		s.launch(slug, 'nowPlaying');
		await s.wait(
			(m) => m.payload?.props?.title === 'Fixture' && m.payload.props.subtitle === 'One, Two'
		);
		const action = await s.wait((m) => m.payload?.props?.title === 'Next');
		s.fire(action.id, 'onAction');
		await s.wait((m) => m.type === 'SHOW_HUD' && m.payload.title === 'Next track');
		assert.deepEqual(
			readFileSync(join(dir, 'spotify.calls'), 'utf8')
				.trim()
				.split('\n')
				.map((l) => JSON.parse(l)),
			[...Object.values(controls), ['Next']]
		);
		s.close();
		const offline = session(t, host, {});
		offline.launch(slug, 'search');
		const submit = await offline.wait(
			(m) => m.payload?.props?.title === 'Search Spotify in Browser'
		);
		offline.fire(submit.id, 'onSubmit', { query: '   ' });
		await offline.wait((m) => m.payload?.title === 'Enter a Spotify search');
		offline.fire(submit.id, 'onSubmit', { query: '  α & b/c?  ' });
		await offline.wait(
			(m) =>
				m.type === 'open' &&
				m.payload.target === 'https://open.spotify.com/search/%CE%B1%20%26%20b%2Fc%3F'
		);
		offline.launch(slug, 'yourLibrary');
		await offline.wait((m) => m.type === 'SHOW_HUD' && m.payload.title.includes('Try Now Playing'));
		offline.launch(slug, 'next', 'no-view');
		await offline.wait(
			(m) => m.type === 'SHOW_HUD' && m.payload.title.includes('Open Spotify Desktop')
		);
	}
);
