// Run outside the WebKit process. X11 reads one pixel on a user click.
// Wayland delegates selection and consent to the desktop portal.
export const picker = String.raw`
import json, os
from gi.repository import GLib, Gio

def portal():
    bus = Gio.bus_get_sync(Gio.BusType.SESSION, None)
    service = "org.freedesktop.portal.Desktop"
    request = "org.freedesktop.portal.Request"
    loop = GLib.MainLoop()
    result = []
    def response(conn, sender, path, interface, signal, params):
        if path != handle:
            return
        result.extend(params.unpack())
        loop.quit()
    # Synchronous call queues signals until the main loop starts.
    sub = bus.signal_subscribe(service, request, "Response", None, None,
        Gio.DBusSignalFlags.NONE, response, None)
    handle, = bus.call_sync(service, "/org/freedesktop/portal/desktop",
        "org.freedesktop.portal.Screenshot", "PickColor",
        GLib.Variant("(sa{sv})", ("", {})), GLib.VariantType.new("(o)"),
        Gio.DBusCallFlags.NONE, 5000, None).unpack()
    GLib.timeout_add_seconds(115, loop.quit)
    loop.run()
    bus.signal_unsubscribe(sub)
    if not result:
        bus.call_sync(service, handle, request, "Close", None, None,
            Gio.DBusCallFlags.NONE, 2000, None)
        raise TimeoutError("Color selection timed out")
    status, values = result
    if status == 1:
        return None
    if status != 0:
        raise RuntimeError("Desktop color selection failed")
    return values["color"]

def x11():
    os.environ["GDK_BACKEND"] = "x11"
    import gi
    gi.require_version("Gtk", "3.0")
    from gi.repository import Gtk, Gdk
    if not Gtk.init_check()[0]:
        raise RuntimeError("No X11 display")
    root = Gdk.get_default_root_window()
    display = root.get_display()
    seat = display.get_default_seat()
    window = Gtk.Invisible.new()
    window.add_events(Gdk.EventMask.BUTTON_PRESS_MASK | Gdk.EventMask.KEY_PRESS_MASK)
    window.show()
    result = []
    def click(widget, event):
        if event.button == 1:
            pixel = Gdk.pixbuf_get_from_window(root, int(event.x_root), int(event.y_root), 1, 1)
            if pixel:
                result.extend(c / 255 for c in pixel.get_pixels()[:3])
        Gtk.main_quit()
    window.connect("button-press-event", click)
    window.connect("key-press-event", lambda w, e: Gtk.main_quit() if e.keyval == Gdk.KEY_Escape else False)
    cursor = Gdk.Cursor.new_for_display(display, Gdk.CursorType.CROSSHAIR)
    if seat.grab(window.get_window(), Gdk.SeatCapabilities.POINTER | Gdk.SeatCapabilities.KEYBOARD,
                 False, cursor, None, None, None) != Gdk.GrabStatus.SUCCESS:
        raise RuntimeError("Cannot grab X11 pointer")
    try:
        GLib.timeout_add_seconds(115, Gtk.main_quit)
        Gtk.main()
    finally:
        seat.ungrab()
        window.destroy()
    return result

color = x11() if os.getenv("DISPLAY") and not os.getenv("WAYLAND_DISPLAY") else portal()
if color:
    print(json.dumps(color))
`;
