// Always start an isolated display. Never send input to the user's desktop.
const { execFileSync } = require('node:child_process');
const { buildSync } = require('esbuild');
const { join } = require('node:path');
const output = buildSync({
	entryPoints: [join(__dirname, '../src/picker.ts')],
	bundle: true,
	platform: 'node',
	write: false
});
const mod = { exports: {} };
new Function('module', output.outputFiles[0].text)(mod);
const probe = `
import os, subprocess, sys
os.environ.pop("WAYLAND_DISPLAY", None)
subprocess.run(["xsetroot","-solid","#ff8000"],check=True)
for action,expected in [(["click","1"],[1,128/255,0]),(["key","Escape"],[])]:
    def send_input():
        subprocess.Popen(["xdotool", "mousemove", "20", "20", *action])
        return False
    GLib.timeout_add(150, send_input)
    assert x11() == expected, action
`;
execFileSync(
	'xvfb-run',
	[
		'-a',
		'-s',
		'-screen 0 800x600x24 -noreset',
		'/usr/bin/python3',
		'-I',
		'-c',
		mod.exports.picker.split('color = x11()')[0] + probe
	],
	{ stdio: 'inherit', timeout: 10000 }
);
