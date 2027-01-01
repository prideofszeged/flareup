// A dedicated process owns the D-Bus connection. The session manager releases
// its cookie automatically when the process exits, including on SIGTERM.
export const inhibitor = `
import os, sys, time
from gi.repository import Gio, GLib
flags, duration, watched = map(int, sys.argv[1:])
bus = Gio.bus_get_sync(Gio.BusType.SESSION, None)
manager = 'org.gnome.SessionManager'
owner, = bus.call_sync('org.freedesktop.DBus', '/org/freedesktop/DBus',
    'org.freedesktop.DBus', 'GetNameOwner', GLib.Variant('(s)', (manager,)),
    GLib.VariantType.new('(s)'), Gio.DBusCallFlags.NONE, 2000, None).unpack()
bus.call_sync(owner, '/org/gnome/SessionManager', manager, 'Inhibit',
    GLib.Variant('(susu)', ('FlareUp', 0, 'Keep awake', flags)),
    GLib.VariantType.new('(u)'), Gio.DBusCallFlags.NONE, 2000, None)
watch = os.pidfd_open(watched) if watched else None
end = time.monotonic() + duration if duration else None
print('ready', flush=True)
import select
while not bus.is_closed():
    delay = min(5, end - time.monotonic()) if end else 5
    if delay <= 0 or select.select([watch] if watched else [], [], [], delay)[0]:
        break
    if not bus.call_sync('org.freedesktop.DBus','/org/freedesktop/DBus',
        'org.freedesktop.DBus','NameHasOwner', GLib.Variant('(s)', (owner,)),
        GLib.VariantType.new('(b)'), Gio.DBusCallFlags.NONE, 2000, None).unpack()[0]:
        break
`;
